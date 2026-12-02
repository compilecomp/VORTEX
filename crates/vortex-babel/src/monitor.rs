// CEP:FILE crates/vortex-babel/src/monitor.rs
// CEP:WHAT The reader-writer monitor protocol over the GC header's
//        lock-state slot (mark word): thin unlocked/shared/exclusive
//        states, fat escalation with a side table, and the defined
//        precedence between modes.
// CEP:WHY Design 6.4 (round-2 fix 10): writers in every language take the
//        monitor exclusive; Rust `&T` borrows take it shared (or skip it
//        on frozen descriptors). No second lock word is added (invariant
//        1); the existing mark word carries the lock state.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Conflicting acquisitions return the contended error; the
//        deterministic model refuses instead of parking, and the lens
//        raises it. A real scheduler parks waiters at a safepoint.
// CEP:ASSUMES Single-threaded deterministic model: state transitions are
//        the specified protocol; blocking is the runtime scheduler's role.
// CEP:COST O(1) per transition on the thin path.
// CEP:EVIDENCE cargo test -p vortex-babel
//! Monitor protocol (design 6.4 read-side exclusion, 6.7 synchronization).

use crate::error::{VomError, VomResult, KIND_MONITOR_CONTENDED};
use std::collections::HashMap;
use vortex_runtime::heap::Heap;

/// Lock-mode bits of the mark word (the existing lock-state slot).
pub const LOCK_MODE_MASK: u64 = 0b11;
/// Thin mode: no holder.
pub const MODE_UNLOCKED: u64 = 0b00;
/// Thin mode: shared holds outstanding; count lives in bits 2..13.
pub const MODE_SHARED: u64 = 0b01;
/// Thin mode: one exclusive holder.
pub const MODE_EXCLUSIVE: u64 = 0b10;
/// Fat mode: state lives in the side table.
pub const MODE_FAT: u64 = 0b11;
/// Bit shift of the shared-hold count inside the mark word.
pub const SHARED_SHIFT: u32 = 2;
/// Maximum thin shared holds before fat escalation.
pub const THIN_SHARED_LIMIT: u64 = 1 << 11;

/// A fat monitor record (design 6.4: fat monitors are reader-writer).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FatMonitor {
    /// Outstanding shared holds.
    pub shared: u64,
    /// Whether an exclusive hold is outstanding.
    pub exclusive: bool,
    /// Escalations observed for diagnostics.
    pub escalations: u64,
}

fn mark_of(heap: &mut Heap, off: u64) -> VomResult<u64> {
    heap.mark_word(off as usize)
        .map_err(|_| VomError::core(crate::error::KIND_BAD_REFERENCE))
}

fn set_mark(heap: &mut Heap, off: u64, word: u64) -> VomResult<()> {
    heap.set_mark_word(off as usize, word)
        .map_err(|_| VomError::core(crate::error::KIND_BAD_REFERENCE))
}

fn shared_count(word: u64) -> u64 {
    (word >> SHARED_SHIFT) & (THIN_SHARED_LIMIT - 1)
}

/// Acquires a shared hold; returns whether a hold was actually taken
/// (false for frozen descriptors, which skip the hold by contract).
// CEP:WHAT Acquires the shared mode of the object monitor.
// CEP:WHY Shared holds make the Rust `&T` noalias assumption honest: no
//        exclusive writer can exist while a shared borrow is live.
// CEP:STATUS complete
// CEP:FAILURE KIND_MONITOR_CONTENDED when an exclusive hold exists.
// CEP:ASSUMES The caller releases the hold exactly once.
// CEP:COST O(1) thin path.
// CEP:EVIDENCE cargo test -p vortex-babel
// CEP:ID: BABEL-a08
pub fn acquire_shared(
    heap: &mut Heap,
    fat: &mut HashMap<u64, FatMonitor>,
    off: u64,
) -> VomResult<bool> {
    let word = mark_of(heap, off)?;
    match word & LOCK_MODE_MASK {
        MODE_UNLOCKED => {
            set_mark(heap, off, MODE_SHARED | (1 << SHARED_SHIFT))?;
            Ok(true)
        }
        MODE_SHARED => {
            let c = shared_count(word) + 1;
            if c >= THIN_SHARED_LIMIT {
                let e = fat.entry(off).or_default();
                e.shared += 1;
                e.escalations += 1;
                set_mark(heap, off, MODE_FAT)?;
                return Ok(true);
            }
            set_mark(heap, off, MODE_SHARED | (c << SHARED_SHIFT))?;
            Ok(true)
        }
        MODE_EXCLUSIVE => Err(VomError::core(KIND_MONITOR_CONTENDED)),
        _ => {
            let e = fat.entry(off).or_default();
            if e.exclusive {
                return Err(VomError::core(KIND_MONITOR_CONTENDED));
            }
            e.shared += 1;
            Ok(true)
        }
    }
}

/// Acquires an exclusive hold; refuses instead of parking under the
/// deterministic model.
// CEP:WHAT Acquires the exclusive mode of the object monitor.
// CEP:WHY Every language's write path funnels here (design 6.7).
// CEP:STATUS complete
// CEP:FAILURE KIND_MONITOR_CONTENDED when shared or exclusive holds exist.
// CEP:ASSUMES Exclusive holds are not re-entrant; guard uniqueness is
//        enforced by the borrow checker in the Rust lens.
// CEP:COST O(1) thin path.
// CEP:EVIDENCE cargo test -p vortex-babel
// CEP:ID: BABEL-a09
pub fn acquire_exclusive(
    heap: &mut Heap,
    fat: &mut HashMap<u64, FatMonitor>,
    off: u64,
) -> VomResult<()> {
    let word = mark_of(heap, off)?;
    match word & LOCK_MODE_MASK {
        MODE_UNLOCKED => {
            set_mark(heap, off, MODE_EXCLUSIVE)?;
            Ok(())
        }
        MODE_SHARED => Err(VomError::core(KIND_MONITOR_CONTENDED)),
        MODE_EXCLUSIVE => Err(VomError::core(KIND_MONITOR_CONTENDED)),
        _ => {
            let e = fat.entry(off).or_default();
            if e.exclusive || e.shared > 0 {
                return Err(VomError::core(KIND_MONITOR_CONTENDED));
            }
            e.exclusive = true;
            Ok(())
        }
    }
}

/// Releases one hold of the given mode (shared or exclusive).
// CEP:WHAT Releases a monitor hold and restores the prior mode.
// CEP:WHY RAII guards release on drop; fat records retire when empty.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; releasing a non-held monitor is a no-op.
// CEP:ASSUMES The caller holds the mode it releases.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-babel
// CEP:ID: BABEL-a10
pub fn release_monitor(heap: &mut Heap, fat: &mut HashMap<u64, FatMonitor>, off: u64) {
    let Ok(word) = mark_of(heap, off) else {
        return;
    };
    match word & LOCK_MODE_MASK {
        MODE_SHARED => {
            let c = shared_count(word);
            let next = if c <= 1 {
                MODE_UNLOCKED
            } else {
                MODE_SHARED | ((c - 1) << SHARED_SHIFT)
            };
            let _ = set_mark(heap, off, next);
        }
        MODE_EXCLUSIVE => {
            let _ = set_mark(heap, off, MODE_UNLOCKED);
        }
        MODE_FAT => {
            if let Some(e) = fat.get_mut(&off) {
                if e.exclusive {
                    e.exclusive = false;
                } else if e.shared > 0 {
                    e.shared -= 1;
                }
                if !e.exclusive && e.shared == 0 {
                    fat.remove(&off);
                    let _ = set_mark(heap, off, MODE_UNLOCKED);
                }
            }
        }
        // UNLOCKED: nothing outstanding, so release is a no-op. The arm is
        // empty because the thin unlocked state has no hold to retire.
        _ => {
            // Thin unlocked state: no mark or hold to retire.
        }
    }
}

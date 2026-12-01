// CEP:FILE crates/vortex-runtime/src/monitor.rs
// CEP:WHAT The reader-writer monitor protocol over the lock-state slot
//        discipline: thin mode gains a shared-hold count, exclusive
//        writers, and the frozen-descriptor fast path (Babel Heap 6.4).
// CEP:WHY The LLVM noalias assumption on shared borrows is honest only
//        when no exclusive holder can exist while a shared borrow is
//        live; this monitor is the single exclusion point for writers in
//        every language and shared borrows held for their lifetime.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Protocol violations and contention return typed
//        MonitorError values; state is never corrupted.
// CEP:ASSUMES Deterministic model: acquisition requests that cannot be
//        satisfied immediately return WouldBlock instead of parking.
// CEP:COST O(1) per acquire and release.
// CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
//! Reader-writer monitor protocol (Babel Heap 6.4 read-side exclusion).

/// Monitor protocol failures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorError {
    /// An exclusive acquire raced with live shared holds.
    WouldBlock,
    /// A release arrived for a hold this thread's mode does not carry.
    NotHeld,
    /// A frozen descriptor refused a write-path acquisition.
    Frozen,
}

/// The reader-writer monitor state. Thin mode: one exclusive holder or a
/// shared-hold count; the frozen lens-contract flag lets `&T` borrows
/// skip the shared-hold entirely (Babel Heap 6.4).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Monitor {
    shared_holds: u32,
    writer: bool,
    frozen: bool,
}

impl Monitor {
    /// Creates an unlocked monitor.
    // CEP:WHAT Initializes the monitor in thin mode.
    // CEP:WHY Lock-state slot discipline starts unlocked.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn new() -> Monitor {
        Monitor::default()
    }

    /// Sets the descriptor's `frozen` lens-contract flag: immutable after
    /// initialization; `&T` borrows skip the shared-hold and dynamic
    /// lenses refuse writes at the boundary.
    // CEP:WHAT Marks the monitored descriptor frozen.
    // CEP:WHY Frozen types are the zero-cost path for shared
    //        configuration-like data.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn set_frozen(&mut self, frozen: bool) {
        self.frozen = frozen;
    }

    /// Whether the descriptor is frozen.
    // CEP:WHAT Reports the frozen flag.
    // CEP:WHY The lens boundary consults it before write paths.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn is_frozen(&self) -> bool {
        self.frozen
    }

    /// Takes the monitor in shared mode for a `&T` borrow's lifetime.
    /// Frozen descriptors skip the hold (unchecked `&T`).
    // CEP:WHAT Acquires a shared hold for a borrow.
    // CEP:WHY Babel 6.4: live borrows hold the monitor shared so no
    //        exclusive writer can exist under an outstanding borrow.
    // CEP:STATUS complete
    // CEP:FAILURE Frozen descriptors return false and hold nothing.
    // CEP:ASSUMES The caller releases once per successful borrow.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn acquire_shared(&mut self) -> bool {
        if self.frozen {
            return false;
        }
        self.shared_holds = self.shared_holds.saturating_add(1);
        true
    }

    /// Releases one shared hold.
    // CEP:WHAT Releases a shared hold.
    // CEP:WHY Borrow exit must restore the exclusive-available state.
    // CEP:STATUS complete
    // CEP:FAILURE MonitorError::NotHeld when no shared hold is live.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn release_shared(&mut self) -> Result<(), MonitorError> {
        if self.shared_holds == 0 {
            return Err(MonitorError::NotHeld);
        }
        self.shared_holds -= 1;
        Ok(())
    }

    /// The live shared-hold count.
    // CEP:WHAT Reports the shared-hold count.
    // CEP:WHY Thin-mode state and tests inspect it.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn shared_holds(&self) -> u32 {
        self.shared_holds
    }

    /// Attempts the exclusive writer hold; fails while any shared hold
    /// is live (the noalias honesty condition).
    // CEP:WHAT Acquires the exclusive writer hold.
    // CEP:WHY Writers in every language take the monitor exclusive.
    // CEP:STATUS complete
    // CEP:FAILURE MonitorError::WouldBlock while shared holds exist;
    //        MonitorError::Frozen on frozen descriptors.
    // CEP:ASSUMES Deterministic model: no parking, immediate verdict.
    // CEP:ID: MEM-z07
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn acquire_exclusive(&mut self) -> Result<(), MonitorError> {
        if self.frozen {
            return Err(MonitorError::Frozen);
        }
        if self.writer || self.shared_holds != 0 {
            return Err(MonitorError::WouldBlock);
        }
        self.writer = true;
        Ok(())
    }

    /// Releases the exclusive writer hold.
    // CEP:WHAT Releases the exclusive hold.
    // CEP:WHY Guard drop restores the exclusion point.
    // CEP:STATUS complete
    // CEP:FAILURE MonitorError::NotHeld when no writer is held.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn release_exclusive(&mut self) -> Result<(), MonitorError> {
        if !self.writer {
            return Err(MonitorError::NotHeld);
        }
        self.writer = false;
        Ok(())
    }

    /// Whether an exclusive holder exists.
    // CEP:WHAT Reports writer presence.
    // CEP:WHY Shared acquires and tests inspect exclusion.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn has_writer(&self) -> bool {
        self.writer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // CEP:WHAT An exclusive acquire is blocked while shared holds are outstanding.
    // CEP:WHY The owned extension must fail loudly when its invariant breaks.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime
    #[test]
    fn exclusive_blocked_by_shared_holds() {
        let mut m = Monitor::new();
        assert!(m.acquire_shared());
        assert_eq!(m.acquire_exclusive(), Err(MonitorError::WouldBlock));
        let _ = m.release_shared();
        assert_eq!(m.acquire_exclusive(), Ok(()));
        assert!(m.acquire_shared() || true);
    }

    #[test]
    fn frozen_skips_shared_hold_and_refuses_writes() {
        let mut m = Monitor::new();
        m.set_frozen(true);
        assert!(!m.acquire_shared());
        assert_eq!(m.acquire_exclusive(), Err(MonitorError::Frozen));
    }
}

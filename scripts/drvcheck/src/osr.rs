// CEP:FILE crates/vortex-passes-driver/src/osr.rs
// CEP:WHAT The OSR data model: interpreter and optimized frames, the
//        total state mapping with its typed rejections (catalogue 230),
//        the frame transfer, partial OSR loop selection (231), and the
//        bailout state mapping totality check (241).
// CEP:WHY design.md line 6383 states OSR entry mid-loop is not covered;
//        this module closes that gap with totality as the key property.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every constructor is total and returns a typed
//        MappingError or BailoutError on violated invariants; no
//        function panics on documented inputs.
// CEP:ASSUMES Interpreter frames are modeled as the LiveValue vector of
//        this module; tier targets are the optimized tiers T2 and T4.
// CEP:COST Mapping build O(live values); transfer O(live values);
//        selection O(n log n) for n loops.
// CEP:EVIDENCE cargo test -p vortex-passes-driver
//! OSR entry, partial OSR, and bailout mapping totality.

use std::collections::HashMap;

// ---------------------------------------------------------------------------
// Live values and frames (catalogue 230 data model)
// ---------------------------------------------------------------------------

/// One value observed in an interpreter frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LiveValue {
    /// A raw integer.
    Int(i64),
    /// A raw float.
    Float(f64),
    /// A heap reference (opaque address or handle).
    Ref(u64),
    /// The NV-1 undefined special.
    Undefined,
}

/// A modeled interpreter frame: registers then locals, plus position.
#[derive(Debug, Clone, PartialEq)]
pub struct InterpFrame {
    /// The method being interpreted.
    pub method: u32,
    /// The program counter of the OSR point (loop header).
    pub pc: usize,
    /// Register values.
    pub regs: Vec<LiveValue>,
    /// Local values.
    pub locals: Vec<LiveValue>,
}

impl InterpFrame {
    /// The number of live values (registers plus locals).
    // CEP:WHAT Returns the live-value count of the frame.
    // CEP:WHY Mapping totality is defined over this count.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn live_len(&self) -> usize {
        self.regs.len() + self.locals.len()
    }

    /// The live value at flat index `i` (registers first, then locals).
    // CEP:WHAT Reads one live value by flat index.
    // CEP:WHY The mapping is defined over the flat live-value space.
    // CEP:STATUS complete
    // CEP:FAILURE None when the index is out of range.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn live(&self, i: usize) -> Option<LiveValue> {
        if i < self.regs.len() {
            Some(self.regs[i])
        } else {
            self.locals.get(i - self.regs.len()).copied()
        }
    }
}

/// A modeled optimized-frame slot vector with the OSR entry position.
#[derive(Debug, Clone, PartialEq)]
pub struct OptimizedFrame {
    /// The method that was entered.
    pub method: u32,
    /// The optimized-frame entry program counter (the OSR point).
    pub entry_pc: usize,
    /// The slot values in optimized-frame order.
    pub slots: Vec<LiveValue>,
}

// ---------------------------------------------------------------------------
// OSR state mapping (catalogue 230)
// ---------------------------------------------------------------------------

/// Why an OSR mapping was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MappingError {
    /// A live value has no optimized-frame slot (a dropped value).
    Unmapped {
        /// The flat live-value index that was never mapped.
        local: usize,
    },
    /// A live value appears in more than one pair (a double map).
    Duplicated {
        /// The flat live-value index that was mapped twice.
        local: usize,
    },
    /// Two live values claim the same optimized-frame slot.
    SlotReuse {
        /// The contested slot.
        slot: u32,
        /// The first live value that claimed it.
        first: usize,
        /// The second live value that claimed it.
        second: usize,
    },
    /// A pair names a live-value index outside the frame.
    LocalOutOfRange {
        /// The offending live-value index.
        local: usize,
        /// The frame live count.
        live_len: usize,
    },
    /// A pair names a slot outside the optimized-frame capacity.
    SlotOutOfRange {
        /// The offending slot.
        slot: u32,
        /// The optimized-frame slot capacity.
        capacity: u32,
    },
}

/// A total, injective map from interpreter-frame live values to
/// optimized-frame slots. The totality property: every live value of the
/// interpreter frame maps to exactly one optimized-frame slot (no drops,
/// no double maps) and no slot receives two values.
#[derive(Debug, Clone, PartialEq)]
pub struct OsrMap {
    /// slot of live value i; Some for every i by construction.
    slot_of: Vec<u32>,
    /// live value assigned to slot s; identity of the mapping inverse.
    live_of_slot: Vec<Option<usize>>,
}

/// Builds and checks an OSR state mapping.
// CEP:WHAT Checks that every live value 0..live_len appears in exactly one
//        pair, that every slot is strictly below the capacity, and that no
//        slot receives two live values; returns the checked map.
// CEP:WHY catalogue 230 requires OSR to transfer every live value into the
//        optimized frame; a dropped or double-mapped value would change
//        program results at the entry point.
// CEP:STATUS complete
// CEP:FAILURE Returns MappingError::Unmapped for a dropped live value,
//        Duplicated for a double-mapped live value, SlotReuse for two live
//        values on one slot, and the OutOfRange variants for bad indices.
// CEP:ASSUMES `pairs` lists (live index, optimized slot) assignments; the
//        optimized frame has exactly `capacity` slots.
// CEP:COST O(pairs + live_len + capacity).
// CEP:ID: JIT-a243
// CEP:EVIDENCE cargo test -p vortex-passes-driver
pub fn build_osr_map(
    live_len: usize,
    capacity: u32,
    pairs: &[(usize, u32)],
) -> Result<OsrMap, MappingError> {
    let mut slot_of: Vec<Option<u32>> = vec![None; live_len];
    let mut live_of_slot: Vec<Option<usize>> = vec![None; capacity as usize];
    for &(local, slot) in pairs {
        if local >= live_len {
            return Err(MappingError::LocalOutOfRange { local, live_len });
        }
        if slot >= capacity {
            return Err(MappingError::SlotOutOfRange { slot, capacity });
        }
        if let Some(first) = live_of_slot[slot as usize] {
            return Err(MappingError::SlotReuse {
                slot,
                first,
                second: local,
            });
        }
        if slot_of[local].is_some() {
            return Err(MappingError::Duplicated { local });
        }
        slot_of[local] = Some(slot);
        live_of_slot[slot as usize] = Some(local);
    }
    for (local, entry) in slot_of.iter().enumerate() {
        if entry.is_none() {
            return Err(MappingError::Unmapped { local });
        }
    }
    Ok(OsrMap {
        slot_of: slot_of.iter().map(|s| s.expect("checked above")).collect(),
        live_of_slot,
    })
}

impl OsrMap {
    /// The optimized-frame slot of one live value (always Some post-check).
    // CEP:WHAT Reads the mapped slot of a live value.
    // CEP:WHY State reconstruction reads slots individually.
    // CEP:STATUS complete
    // CEP:FAILURE None only for an out-of-range index; a checked map is
    //            total over 0..live_len.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn slot_of(&self, local: usize) -> Option<u32> {
        self.slot_of.get(local).copied()
    }

    /// The live value mapped into one slot.
    // CEP:WHAT Reads the inverse mapping of a slot.
    // CEP:WHY Bounded rollback into the interpreter needs the inverse.
    // CEP:STATUS complete
    // CEP:FAILURE None for slots no live value occupies.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn live_of_slot(&self, slot: u32) -> Option<usize> {
        self.live_of_slot.get(slot as usize).copied().flatten()
    }

    /// The optimized-frame slot capacity implied by the mapping.
    // CEP:WHAT Returns the capacity of the mapping.
    // CEP:WHY The transfer allocates exactly this many slots.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn capacity(&self) -> usize {
        self.live_of_slot.len()
    }
}

/// Transfers an interpreter frame into the optimized frame at an OSR point.
// CEP:WHAT Copies every live value into its mapped slot and returns the
//        optimized frame positioned at the OSR point.
// CEP:WHY catalogue 230: replace executing code with the optimized version
//        mid-execution without losing a single live value.
// CEP:STATUS complete
// CEP:FAILURE Returns MappingError::Unmapped when the map does not cover
//            the frame's live count (frame/map mismatch) and
//            LocalOutOfRange on a corrupt map.
// CEP:ASSUMES The map was built for a frame with the same live count.
// CEP:COST O(live_len).
// CEP:ID: JIT-a244
// CEP:EVIDENCE cargo test -p vortex-passes-driver
pub fn osr_transfer(frame: &InterpFrame, map: &OsrMap) -> Result<OptimizedFrame, MappingError> {
    if map.slot_of.len() != frame.live_len() {
        return Err(MappingError::Unmapped {
            local: frame.live_len(),
        });
    }
    let mut slots = vec![LiveValue::Undefined; map.capacity()];
    for i in 0..frame.live_len() {
        let slot = map
            .slot_of(i)
            .ok_or(MappingError::Unmapped { local: i })? as usize;
        let v = frame.live(i).ok_or(MappingError::LocalOutOfRange {
            local: i,
            live_len: frame.live_len(),
        })?;
        slots[slot] = v;
    }
    Ok(OptimizedFrame {
        method: frame.method,
        entry_pc: frame.pc,
        slots,
    })
}

// ---------------------------------------------------------------------------
// Partial OSR (catalogue 231)
// ---------------------------------------------------------------------------

/// Observed heat of one loop: method, loop-header pc, back-edge count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoopHeat {
    /// The method containing the loop.
    pub method: u32,
    /// The loop-header program counter.
    pub header_pc: usize,
    /// Observed back-edge iterations.
    pub iterations: u64,
}

/// The optimized tier an OSR entry targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TierTarget {
    /// The T2 optimizing tier.
    T2,
    /// The T4 trace tier.
    T4,
}

/// One OSR entry point selected for installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OsrPoint {
    /// The method containing the loop.
    pub method: u32,
    /// The loop-header program counter of the entry.
    pub header_pc: usize,
    /// The optimized tier the entry targets.
    pub target: TierTarget,
}

/// Selects OSR entries for the hottest loops only (catalogue 231).
// CEP:WHAT Returns one OSR point per loop whose observed iterations reach
//        the threshold, in (method, pc) order; cold loops stay interpreted.
// CEP:WHY partial OSR limits OSR compile cost to the hot loops; cold loops
//        would pay entry overhead without payoff.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; loops below the threshold are skipped, never
//            mis-ranked.
// CEP:ASSUMES Heat observations are the current counters; the threshold is
//            the tier policy (T0 6.10 default 100 iterations).
// CEP:COST O(n log n) for the ordering of n loops.
// CEP:ID: JIT-a245
// CEP:EVIDENCE cargo test -p vortex-passes-driver
pub fn osr_entries(heat: &[LoopHeat], threshold: u64) -> Vec<OsrPoint> {
    let mut hot: Vec<LoopHeat> = heat
        .iter()
        .copied()
        .filter(|h| h.iterations >= threshold)
        .collect();
    hot.sort_by_key(|h| (h.method, h.header_pc));
    hot.iter()
        .map(|h| OsrPoint {
            method: h.method,
            header_pc: h.header_pc,
            target: TierTarget::T2,
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Bailout state mapping totality (catalogue 241)
// ---------------------------------------------------------------------------

/// Why a bailout state mapping was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BailoutError {
    /// A live value has no entry in the bailout state.
    Unmapped {
        /// The live-value index missing from the state.
        local: usize,
    },
    /// Two live values share one bailout slot.
    SlotReuse {
        /// The contested slot.
        slot: u32,
        /// The first live value on it.
        first: usize,
        /// The second live value on it.
        second: usize,
    },
    /// A live value appears more than once in the state.
    Duplicated {
        /// The live-value index that repeats.
        local: usize,
    },
    /// An entry names a live-value index outside the frame.
    LocalOutOfRange {
        /// The offending live-value index.
        local: usize,
        /// The frame live count.
        live_len: usize,
    },
}

/// Checks bailout-state totality for one deopt point (catalogue 241).
// CEP:WHAT Verifies that every live value 0..live_len appears in exactly
//        one (live, slot) entry and that no slot receives two live values.
// CEP:WHY vortex-ir::deopt::DeoptMeta silently overwrites duplicate slots
//        of a later duplicate; the builder contract requires the input
//        mapping to be total before that dedup may run, so the missing
//        totality check lives here and is run before DeoptMeta::new.
// CEP:STATUS complete
// CEP:FAILURE Returns BailoutError::Unmapped for a missing live value,
//            SlotReuse for two live values on one slot, Duplicated
//            for a repeated live value, and LocalOutOfRange for a bad
//            index.
// CEP:ASSUMES `entries` lists (live index, bailout slot) pairs; the check
//        is the mapping totality property of the design's bailout state.
// CEP:COST O(entries + live_len).
// CEP:ID: JIT-a249
// CEP:EVIDENCE cargo test -p vortex-passes-driver
pub fn check_bailout_totality(live_len: usize, entries: &[(usize, u32)]) -> Result<(), BailoutError> {
    let mut seen: Vec<Option<u32>> = vec![None; live_len];
    let mut slot_owner: HashMap<u32, usize> = HashMap::new();
    for &(local, slot) in entries {
        if local >= live_len {
            return Err(BailoutError::LocalOutOfRange { local, live_len });
        }
        if let Some(first) = slot_owner.get(&slot).copied() {
            return Err(BailoutError::SlotReuse {
                slot,
                first,
                second: local,
            });
        }
        slot_owner.insert(slot, local);
        if seen[local].is_some() {
            return Err(BailoutError::Duplicated { local });
        }
        seen[local] = Some(slot);
    }
    for (local, entry) in seen.iter().enumerate() {
        if entry.is_none() {
            return Err(BailoutError::Unmapped { local });
        }
    }
    Ok(())
}

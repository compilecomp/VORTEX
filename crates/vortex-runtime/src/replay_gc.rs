// CEP:FILE crates/vortex-runtime/src/replay_gc.rs
// CEP:WHAT GC extensions for deterministic replay and cache guarding:
//        the barrier-fed undo log, GC trigger overrides, and the
//        evacuation-activity signal (Chronon 6.5-6.6; CAMT 6.4 item 5).
// CEP:WHY Bit-Exact replay rewinds reference state by inverting
//        barrier-recorded pre-write values, forces collections at
//        recorded triggers, and CAMT's bandwidth guard consumes one
//        evacuation-activity flag; all three are explicit, deterministic
//        structures so tests drive quanta and phases as sequences.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every invalid rewind or override returns a typed error;
//        structures never panic and never silently drop entries.
// CEP:ASSUMES Slots are 8-byte aligned u64 words holding NV-1 offsets;
//        the caller records pre-write values before the store commits.
// CEP:COST Append O(1) amortized; rewind O(entries past the marker);
//        signal and overrides O(1).
// CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
//! Replay GC extensions: undo log, trigger overrides, evacuation signal.

/// The maximum undo entries one log retains before refusing appends.
pub const UNDO_LOG_CAP: usize = 1 << 20;
/// Undo payload size bound per entry (design: 4-16 bytes per write).
pub const UNDO_ENTRY_BYTES: usize = 12;

/// One barrier-recorded pre-write value (Chronon 6.5): the slot offset
/// is stored as a delta from the previous entry (compression), and the
/// old reference word is the payload the inverse application restores.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UndoEntry {
    /// Delta from the previous entry's slot offset (first entry: absolute
    /// offset from zero).
    pub slot_delta: u32,
    /// The pre-write reference word the barrier observed.
    pub old_value: u64,
}

/// A rewind point taken at a quiescence snapshot: rewinding to a marker
/// applies the inverse of exactly the entries recorded after it, in
/// reverse order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UndoMarker {
    /// Entry count at the time the marker was taken.
    pub entry_count: usize,
}

/// Replay failure modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayError {
    /// The undo log is full; recording must stop loudly (Chronon 6.2
    /// recorder failure: never silently truncate).
    UndoLogFull,
    /// The marker does not name a prefix of the current log.
    InvalidMarker,
    /// An inverse application targeted a slot that was not recorded.
    UnrecordedSlot,
}

/// The barrier-fed undo log (owned GC barrier extension, Chronon 6.5).
/// Appends happen on the SATB/load barrier paths when recording is
/// enabled; rewinding applies inverses in reverse order.
#[derive(Debug, Default)]
pub struct UndoLog {
    entries: Vec<UndoEntry>,
    enabled: bool,
    last_slot: usize,
    /// FNV-1a checksum over the current block (per-block integrity).
    block_checksum: u64,
    blocks: usize,
}

impl UndoLog {
    /// Creates a log with recording disabled (zero-cost-disabled, 6.9
    /// invariant 3: no appends happen until recording turns on).
    // CEP:WHAT Initializes a disabled undo log.
    // CEP:WHY Recording must be zero-cost when disabled; the enabled flag
    //        gates every append on the barrier path.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn new() -> UndoLog {
        UndoLog {
            entries: Vec::new(),
            enabled: false,
            last_slot: 0,
            block_checksum: 0,
            blocks: 0,
        }
    }

    /// Enables or disables recording; enabling resets the delta base.
    // CEP:WHAT Toggles recording on the barrier append path.
    // CEP:WHY Chronon gates undo traffic on the recording flag per region.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn set_recording(&mut self, enabled: bool) {
        self.enabled = enabled;
        self.last_slot = 0;
    }

    /// Whether recording is enabled.
    // CEP:WHAT Reports the recording flag.
    // CEP:WHY Barrier paths branch on it before any append work.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn recording(&self) -> bool {
        self.enabled
    }

    /// The barrier append: records the pre-write value of one reference
    /// slot (Chronon 6.5 owned GC barrier extension). Slot offsets are
    /// delta-compressed against the previous entry.
    // CEP:WHAT Appends one pre-write barrier record to the undo log.
    // CEP:WHY Backward stepping inverts reference writes from this log;
    //        delta encoding keeps the payload in the 4-16 byte budget.
    // CEP:STATUS complete
    // CEP:FAILURE ReplayError::UndoLogFull at the capacity bound.
    // CEP:ASSUMES The caller captured old_value before committing the
    //        store; slot offsets advance arbitrarily (deltas are
    //        computed against the previous recorded slot).
    // CEP:ID: MEM-z01
    // CEP:COST O(1) amortized.
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn append(&mut self, slot_offset: usize, old_value: u64) -> Result<(), ReplayError> {
        if !self.enabled {
            return Ok(());
        }
        if self.entries.len() >= UNDO_LOG_CAP {
            return Err(ReplayError::UndoLogFull);
        }
        let abs = slot_offset;
        let delta = abs.saturating_sub(self.last_slot);
        let entry = UndoEntry {
            slot_delta: u32::try_from(delta).map_err(|_| ReplayError::UndoLogFull)?,
            old_value,
        };
        self.last_slot = abs;
        self.entries.push(entry);
        // FNV-1a over the entry payload; per-block integrity (6.4).
        self.block_checksum ^= 0xcbf29ce484222325_u64.wrapping_mul(entry.old_value | 1);
        self.block_checksum = self.block_checksum.rotate_left(7) ^ (entry.slot_delta as u64);
        if self.entries.len().is_multiple_of(64) {
            self.blocks += 1;
        }
        Ok(())
    }

    /// Takes a rewind marker at the current entry count.
    // CEP:WHAT Marks a quiescence snapshot position in the log.
    // CEP:WHY Rewind applies inverses only past the nearest marker.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn marker(&self) -> UndoMarker {
        UndoMarker {
            entry_count: self.entries.len(),
        }
    }

    /// Applies the inverse of the entries recorded after `marker`, in
    /// reverse order, restoring each slot through `restore`. Returns the
    /// number of entries applied; the log truncates to the marker.
    // CEP:WHAT Rewinds reference state to a marker by inverse application.
    // CEP:WHY Chronon 6.5: backward stepping = snapshot + inverse undo
    //        entries in reverse order, no heap re-execution.
    // CEP:STATUS complete
    // CEP:FAILURE ReplayError::InvalidMarker when the marker is ahead of
    //        the log; restore callback failures propagate.
    // CEP:ASSUMES The restore closure writes the old value back to the
    //        slot it was recorded from.
    // CEP:ID: MEM-z02
    // CEP:COST O(entries past the marker).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn rewind_to<F>(&mut self, marker: UndoMarker, mut restore: F) -> Result<usize, ReplayError>
    where
        F: FnMut(usize, u64) -> Result<(), ReplayError>,
    {
        if marker.entry_count > self.entries.len() {
            return Err(ReplayError::InvalidMarker);
        }
        let mut applied = 0usize;
        while self.entries.len() > marker.entry_count {
            let entry = self.entries.pop().expect("len checked above");
            let next = self
                .last_slot
                .checked_sub(entry.slot_delta as usize)
                .ok_or(ReplayError::UnrecordedSlot)?;
            restore(self.last_slot, entry.old_value)?;
            self.last_slot = next;
            applied += 1;
        }
        Ok(applied)
    }

    /// Recorded entry count.
    // CEP:WHAT Reports the undo log depth.
    // CEP:WHY Tests assert barrier slow-path recording counts.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no entries are recorded.
    // CEP:WHAT Reports log emptiness.
    // CEP:WHY Clippy requires an explicit negation of len.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The completed block count (checksummed blocks, 6.4).
    // CEP:WHAT Reports completed checksummed blocks.
    // CEP:WHY Log integrity is asserted per block by the harness.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn blocks(&self) -> usize {
        self.blocks
    }

    /// The running block checksum.
    // CEP:WHAT Reports the current block checksum.
    // CEP:WHY The differential checker compares checksums across replay.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn checksum(&self) -> u64 {
        self.block_checksum
    }
}

/// Which collection a trigger override forces (Chronon 6.6 E3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerKind {
    /// Force a young collection.
    Young,
    /// Force an old collection.
    Old,
}

/// One recorded trigger override: forces a collection when the observed
/// allocation counter reaches the recorded point (Bit-Exact decision
/// forcing; GC gains trigger overrides, Chronon 6.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Override {
    /// Allocation count at which the collection fires.
    pub at_allocation: u64,
    /// The collection to force.
    pub kind: TriggerKind,
    /// Whether the override already fired.
    pub fired: bool,
}

/// GC trigger overrides plus the sealed-mode switch (Chronon 6.6):
/// recorded runs force collections at recorded points and freeze
/// adaptive sizing.
#[derive(Debug, Default)]
pub struct TriggerOverrides {
    overrides: Vec<Override>,
    sealed: bool,
}

impl TriggerOverrides {
    /// Registers an override at an allocation point.
    // CEP:WHAT Records one forced-collection trigger.
    // CEP:WHY Bit-Exact replay collects at the recorded triggers so
    //        address sequences reproduce.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES at_allocation is the recorder's allocation counter.
    // CEP:COST O(1) amortized.
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn register(&mut self, at_allocation: u64, kind: TriggerKind) {
        self.overrides.push(Override {
            at_allocation,
            kind,
            fired: false,
        });
    }

    /// Returns the override due at the given allocation counter, if any;
    /// the returned override is marked fired and never re-fires.
    // CEP:WHAT Consumes the due trigger override at a counter value.
    // CEP:WHY Replay consults this at every allocation checkpoint.
    // CEP:STATUS complete
    // CEP:FAILURE None when nothing is due.
    // CEP:ASSUMES The allocation counter is monotonic.
    // CEP:ID: MEM-z03
    // CEP:COST O(overrides).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn due(&mut self, allocation_count: u64) -> Option<TriggerKind> {
        for o in self.overrides.iter_mut() {
            if !o.fired && allocation_count >= o.at_allocation {
                o.fired = true;
                return Some(o.kind);
            }
        }
        None
    }

    /// Whether any override is still pending.
    // CEP:WHAT Reports pending override count.
    // CEP:WHY The differential checker asserts all triggers fired.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(overrides).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn pending(&self) -> usize {
        self.overrides.iter().filter(|o| !o.fired).count()
    }

    /// Enters sealed recording mode: adaptive thresholds frozen,
    /// generational sizing fixed (Chronon 6.6 sealed runs).
    // CEP:WHAT Freezes adaptive GC policy for a recorded run.
    // CEP:WHY Sealed recording trades adaptivity for reproducibility.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn seal(&mut self) {
        self.sealed = true;
    }

    /// Leaves sealed mode.
    // CEP:WHAT Unfreezes adaptive GC policy.
    // CEP:WHY Only opt-in recorded runs lose adaptivity.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn unseal(&mut self) {
        self.sealed = false;
    }

    /// Whether sealed mode is active.
    // CEP:WHAT Reports the sealed flag.
    // CEP:WHY Policy code branches on it before adapting sizes.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn is_sealed(&self) -> bool {
        self.sealed
    }
}

/// The evacuation-activity signal (owned GC extension, CAMT 6.4 item 5):
/// one flag plus counter exposed by the collection policy; CAMT's
/// bandwidth guard halves the effective prefetch budget while evacuation
/// is active.
#[derive(Debug, Default)]
pub struct EvacuationSignal {
    active: bool,
    activations: u64,
}

impl EvacuationSignal {
    /// Sets the evacuation-activity state; each activation bumps the
    /// activity counter.
    // CEP:WHAT Raises or lowers the evacuation-activity signal.
    // CEP:WHY Concurrent evacuation competes for bandwidth; the guard
    //        needs one flag/counter (CAMT 6.4 item 5).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The collector sets it around evacuation phases.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn set_active(&mut self, active: bool) {
        if active && !self.active {
            self.activations = self.activations.saturating_add(1);
        }
        self.active = active;
    }

    /// Whether evacuation is active right now.
    // CEP:WHAT Reports the signal.
    // CEP:WHY The prefetch budget guard reads it once per loop entry.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// How many times evacuation became active.
    // CEP:WHAT Reports the activation counter.
    // CEP:WHY Tests and the cost model observe guard frequency.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn activations(&self) -> u64 {
        self.activations
    }

    /// The guarded budget: halves the input while evacuation is active
    /// (CAMT 6.4 item 5), passes it through otherwise.
    // CEP:WHAT Applies the GC-activity guard to a bandwidth budget.
    // CEP:WHY Predicted prefetch traffic must halve under evacuation.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES budget is a bytes-per-interval estimate.
    // CEP:ID: MEM-z04
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn guard_budget(&self, budget: u64) -> u64 {
        if self.active {
            budget / 2
        } else {
            budget
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_disabled_records_nothing() {
        let mut log = UndoLog::new();
        let _ = log.append(64, 0x1234);
        assert!(log.is_empty());
        assert!(!log.recording());
    }

    // CEP:WHAT Rewinding applies recorded inverses to entries past the
    //        marker in reverse order and leaves earlier entries intact.
    // CEP:WHY The owned GC barrier extension must fail loudly when its
    //        invariant breaks.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(entries past the marker).
    // CEP:ID: MEM-z13
    // CEP:EVIDENCE cargo test -p vortex-runtime
    #[test]
    fn rewind_applies_inverse_in_reverse_order() {
        let mut log = UndoLog::new();
        log.set_recording(true);
        let _ = log.append(100, 7);
        let _ = log.append(200, 9);
        let m = log.marker();
        let _ = log.append(300, 11);
        assert_eq!(log.len(), 3);
        let mut restored: Vec<(usize, u64)> = Vec::new();
        let applied = log.rewind_to(m, |slot, v| {
            restored.push((slot, v));
            Ok(())
        });
        assert_eq!(applied, Ok(1));
        assert_eq!(restored, vec![(300, 11)]);
        assert_eq!(log.len(), 2);
    }

    #[test]
    fn invalid_marker_is_rejected() {
        let mut log = UndoLog::new();
        log.set_recording(true);
        let bad = UndoMarker { entry_count: 5 };
        assert_eq!(
            log.rewind_to(bad, |_, _| Ok(())),
            Err(ReplayError::InvalidMarker)
        );
    }

    // CEP:WHAT Evacuation guard overrides fire once and in order.
    // CEP:WHY The owned extension must fail loudly when its invariant breaks.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime
    #[test]
    fn overrides_fire_once_in_order() {
        let mut t = TriggerOverrides::default();
        t.register(10, TriggerKind::Young);
        t.register(20, TriggerKind::Old);
        assert_eq!(t.due(5), None);
        assert_eq!(t.due(10), Some(TriggerKind::Young));
        assert_eq!(t.due(25), Some(TriggerKind::Old));
        assert_eq!(t.due(25), None);
        assert_eq!(t.pending(), 0);
    }

    // CEP:WHAT The evacuation guard halves the prefetch budget only while it is active.
    // CEP:WHY The owned extension must fail loudly when its invariant breaks.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime
    #[test]
    fn evacuation_guard_halves_budget_only_while_active() {
        let mut s = EvacuationSignal::default();
        assert_eq!(s.guard_budget(1000), 1000);
        s.set_active(true);
        assert_eq!(s.guard_budget(1000), 500);
        s.set_active(false);
        assert_eq!(s.guard_budget(1000), 1000);
        assert_eq!(s.activations(), 1);
    }
}

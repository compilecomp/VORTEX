// CEP:FILE crates/vortex-chronon/src/undo.rs
// CEP:WHAT Barrier-fed undo log: pre-write heap words appended at the
//        write-barrier boundary, with reverse-order inverse application
//        for backward stepping between quiescence snapshots.
// CEP:WHY Design 6.5: the write-barrier paths gain an undo append while
//        recording is enabled, and backward stepping rewinds reference
//        writes by applying the inverse of the undo entries in reverse
//        order. The barrier boundary is owned here as a plain event enum;
//        vortex_runtime::replay_gc is deliberately not used so the chronon
//        contract stays self-contained.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Heap read and write failures (Trap) propagate to the caller.
//        A failed pre-read appends nothing; a failed write leaves the
//        appended entry in place, which stays consistent because the
//        pre-write word it records is still the live word.
// CEP:ASSUMES Slots are 8-byte aligned offsets inside the heap arena.
// CEP:COST O(1) amortized append; a rewind applies k entries in O(k).
// CEP:EVIDENCE cargo test -p vortex-chronon
//! Barrier-fed undo log (design 6.5).

use vortex_runtime::heap::Heap;
use vortex_runtime::trap::RtResult;
use vortex_runtime::trap::Trap;

/// The plain write-barrier boundary that feeds the undo log (design 6.5:
/// the barrier paths gain an undo append while recording is enabled).
///
/// This crate owns the boundary vocabulary; the runtime replay-GC types are
/// not reused so the chronon contract remains self-contained.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarrierEvent {
    /// A pre-write barrier observed a store about to land; the undo append
    /// happens at this boundary, before the write is applied.
    PreWrite {
        /// Slot the store targets.
        slot: usize,
    },
    /// A post-write barrier observed the store completion.
    PostWrite {
        /// Slot the store landed on.
        slot: usize,
    },
    /// A rewind applied the inverse of one undo entry through the barrier
    /// boundary (backward stepping, design 6.5).
    Rewind {
        /// Slot the inverse restored.
        slot: usize,
        /// Word restored by the inverse.
        restored: u64,
    },
}

/// One inverse-applicable undo entry: a slot and the word that was on it
/// before the recorded write (design 6.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UndoEntry {
    /// Heap slot offset the write targeted.
    pub slot: usize,
    /// Pre-write word; applying the inverse restores it.
    pub prev_word: u64,
}

/// The per-run undo log: pre-write words appended by the barrier boundary
/// and applied in reverse order by rewind_to (design 6.5).
#[derive(Debug, Clone, Default)]
pub struct UndoLog {
    entries: Vec<UndoEntry>,
    barrier_events: Vec<BarrierEvent>,
}

impl UndoLog {
    /// Creates an empty undo log.
    // CEP:WHAT Creates an empty undo log.
    // CEP:WHY Every run starts with no recorded writes.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn new() -> UndoLog {
        UndoLog::default()
    }

    /// Number of recorded entries.
    // CEP:WHAT Reports the entry count.
    // CEP:WHY Snapshots and replay checkpoints pin their undo length.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the log holds no entries.
    // CEP:WHAT Reports emptiness.
    // CEP:WHY Clippy requires an explicit negation of len.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The recorded entries in append order.
    // CEP:WHAT Returns the entries.
    // CEP:WHY Tests and diagnostics inspect the recorded pre-write words.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn entries(&self) -> &[UndoEntry] {
        &self.entries
    }

    /// The barrier boundary events in observation order.
    // CEP:WHAT Returns the barrier events.
    // CEP:WHY The boundary is part of the model: tests assert that the
    //        pre-write append lands before the write is applied.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn barrier_events(&self) -> &[BarrierEvent] {
        &self.barrier_events
    }

    /// Records one write through the barrier boundary: reads the pre-write
    /// word, appends the undo entry, then applies the write (design 6.5:
    /// the barrier path gains an undo append while recording is enabled).
    // CEP:WHAT Reads the pre-write word, appends it, then writes the slot.
    // CEP:WHY Design 6.5: undo traffic is write-barrier traffic; the append
    //        happens at the pre-write boundary so the inverse is always
    //        applicable and the guest write itself never stalls.
    // CEP:STATUS complete
    // CEP:FAILURE Trap from read_slot or write_slot propagates; a failed
    //        read appends nothing, a failed write leaves the appended
    //        entry, whose pre-word is still the live word (consistent).
    // CEP:ASSUMES slot + 8 lies inside the heap arena and slot is
    //        8-byte aligned.
    // CEP:COST O(1) amortized append plus O(1) slot write.
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn record_write(&mut self, heap: &mut Heap, slot: usize, word: u64) -> RtResult<()> {
        if !slot.is_multiple_of(8) {
            return Err(Trap::BadReference {
                offset: slot as u64,
            });
        }
        let prev_word = heap.read_slot(slot)?;
        self.entries.push(UndoEntry { slot, prev_word });
        self.barrier_events.push(BarrierEvent::PreWrite { slot });
        heap.write_slot(slot, word)?;
        self.barrier_events.push(BarrierEvent::PostWrite { slot });
        Ok(())
    }

    /// Applies the inverse of the undo entries in reverse order until only
    /// `keep` entries remain, restoring every affected slot to its pre-write
    /// word (design 6.5 backward stepping).
    // CEP:WHAT Pops entries past `keep` and restores their pre-write words.
    // CEP:WHY Design 6.5: backward stepping rewinds reference state by
    //        applying inverses in reverse order, with no heap re-execution.
    // CEP:STATUS complete
    // CEP:FAILURE A write_slot failure propagates mid-rewind; entries not
    //        yet applied remain in the log so the rewind can resume.
    // CEP:ASSUMES `keep` never exceeds the current entry count; a larger
    //        value is a no-op returning zero applied inverses.
    // CEP:COST O(entries past keep), one slot write per inverse.
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn rewind_to(&mut self, heap: &mut Heap, keep: usize) -> RtResult<usize> {
        let mut applied = 0usize;
        while self.entries.len() > keep {
            // The loop condition guarantees an entry is present.
            let entry = self.entries.pop().expect("entry present under guard");
            heap.write_slot(entry.slot, entry.prev_word)?;
            self.barrier_events.push(BarrierEvent::Rewind {
                slot: entry.slot,
                restored: entry.prev_word,
            });
            applied += 1;
        }
        Ok(applied)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vortex_runtime::heap::{Heap, HeapConfig};

    fn small_heap() -> Heap {
        Heap::new(HeapConfig::default())
    }

    fn first_region_start(heap: &Heap) -> usize {
        let (start, _) = heap.region_bounds(0).expect("region 0 exists");
        start
    }

    /// record_write appends the pre-write word and applies the write; the
    /// barrier boundary observes PreWrite before the value lands.
    // CEP:WHAT Records two writes and checks entries plus barrier order.
    // CEP:WHY Design 6.5: the pre-write word must be appended before the
    //        write lands so the inverse is always applicable.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES Region 0 starts at an aligned slot.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    #[test]
    fn record_write_captures_pre_word() {
        let mut heap = small_heap();
        let slot = first_region_start(&heap);
        heap.write_slot(slot, 11).expect("initial word");
        let mut undo = UndoLog::new();
        undo.record_write(&mut heap, slot, 22).expect("write");
        undo.record_write(&mut heap, slot, 33).expect("write");
        assert_eq!(heap.read_slot(slot).expect("read"), 33);
        assert_eq!(undo.len(), 2);
        assert_eq!(
            undo.entries(),
            &[
                UndoEntry {
                    slot,
                    prev_word: 11
                },
                UndoEntry {
                    slot,
                    prev_word: 22
                },
            ]
        );
        assert_eq!(undo.barrier_events()[0], BarrierEvent::PreWrite { slot });
    }

    /// rewind_to restores pre-write words in reverse order and truncates
    /// the log to the requested length.
    // CEP:WHAT Rewinds three writes to one entry and checks the restored
    //        word and the trailing Rewind boundary event.
    // CEP:WHY Design 6.5: inverses apply in reverse order, so the last
    //        write is undone first and the surviving entry stays intact.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES Region 0 starts at an aligned slot.
    // CEP:COST O(entries past keep).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a36
    #[test]
    fn rewind_applies_inverses_in_reverse_order() {
        let mut heap = small_heap();
        let slot = first_region_start(&heap);
        heap.write_slot(slot, 1).expect("initial word");
        let mut undo = UndoLog::new();
        undo.record_write(&mut heap, slot, 2).expect("write");
        undo.record_write(&mut heap, slot, 3).expect("write");
        undo.record_write(&mut heap, slot, 4).expect("write");
        let applied = undo.rewind_to(&mut heap, 1).expect("rewind");
        assert_eq!(applied, 2);
        assert_eq!(heap.read_slot(slot).expect("read"), 2);
        assert_eq!(undo.len(), 1);
        assert_eq!(
            undo.barrier_events()[undo.barrier_events().len() - 1],
            BarrierEvent::Rewind { slot, restored: 2 }
        );
    }

    /// Unaligned slots are refused at the barrier boundary and rewinding
    /// below the current length is a no-op.
    // CEP:WHAT Refuses an unaligned slot and no-ops a long rewind.
    // CEP:WHY The barrier boundary must not append garbage, and a rewind
    //        below zero entries must not underflow the log.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    #[test]
    fn unaligned_slot_refused_and_noop_rewind() {
        let mut heap = small_heap();
        let slot = first_region_start(&heap) + 4;
        let mut undo = UndoLog::new();
        assert!(undo.record_write(&mut heap, slot, 7).is_err());
        assert!(undo.is_empty());
        let applied = undo.rewind_to(&mut heap, 5).expect("noop rewind");
        assert_eq!(applied, 0);
    }
}

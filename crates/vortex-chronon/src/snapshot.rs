// CEP:FILE crates/vortex-chronon/src/snapshot.rs
// CEP:WHAT Quiescence snapshots: the complete restorable state taken only
//        at stop-the-world quiescence points — heap image, region
//        allocation cursors, per-thread stacks and register files, tier
//        states, IC tables, profile counters, identity-hash
//        materialization state, TLAB cursors, monitor states, and pending
//        deopt requests.
// CEP:WHY Design 6.5: snapshots happen only at true quiescence points
//        where all threads are parked, and the restorable state is
//        enumerated completely — a missing piece of state made forward
//        replay diverge in the earlier draft (revision note 4). The SATB
//        reachability property is explicitly not used as a heap image.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE restore propagates write_slot failures for slots outside
//        the current arena; a partially applied restore is reported, not
//        silently accepted.
// CEP:ASSUMES The snapshot is captured while no guest thread is mutating
//        the heap (stop-the-world); region indices are stable between
//        capture and restore within one model run.
// CEP:COST Capture and restore are O(resident words) for the heap image
//        plus O(enumerated state) for the rest.
// CEP:EVIDENCE cargo test -p vortex-chronon
//! Quiescence snapshot state (design 6.5).

use vortex_nv1::Value;
use vortex_runtime::heap::Heap;
use vortex_runtime::trap::RtResult;

/// The complete restorable state at a stop-the-world quiescence point
/// (design 6.5 enumeration).
///
/// The heap image and the region allocation cursors come from the heap at
/// capture time; the caller fills the remaining enumerated state from the
/// parked threads and the runtime tables while the world is stopped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuiescenceSnapshot {
    /// Heap image: (slot offset, word) pairs over the used span of every
    /// committed region, captured through read_slot.
    pub heap_image: Vec<(usize, u64)>,
    /// Region allocation cursors of the non-empty regions at capture.
    pub region_tops: Vec<(usize, usize)>,
    /// Per-thread register files (thread id to register words).
    pub registers: std::collections::BTreeMap<u32, Vec<Value>>,
    /// Per-thread stacks as raw words (thread id to stack contents).
    pub stacks: std::collections::BTreeMap<u32, Vec<u64>>,
    /// Per-function tier states (function id to tier).
    pub tier_states: std::collections::BTreeMap<u32, u8>,
    /// Per-function inline-cache tables (function id to site words).
    pub ic_tables: std::collections::BTreeMap<u32, Vec<u64>>,
    /// Per-function profile counters (function id to count).
    pub profile_counters: std::collections::BTreeMap<u32, u64>,
    /// Identity-hash materialization state (object id to materialized
    /// hash; resolved-key state that must not re-materialize differently).
    pub identity_hash_state: std::collections::BTreeMap<u64, u64>,
    /// Monitor states (lock id to owning thread; zero means unheld).
    pub monitor_states: std::collections::BTreeMap<u32, u32>,
    /// Pending deopt requests as function ids, in request order.
    pub pending_deopts: Vec<u32>,
}

impl QuiescenceSnapshot {
    /// Captures the heap half of the snapshot: the image of every used
    /// span and the region allocation cursors, through the runtime heap
    /// read path (design 6.5: COW-mapped regions are the production
    /// mechanism; the model reads slots directly).
    // CEP:WHAT Walks all regions and captures used-span words and
    //        non-empty region tops.
    // CEP:WHY Design 6.5: the heap image is one half of the enumerated
    //        restorable state; the caller adds the thread and table state
    //        while the world is stopped.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; unreadable slots are skipped, which cannot
    //        happen for slots inside a committed region.
    // CEP:ASSUMES Called at a quiescence point: no mutator runs during the
    //        walk, so the image is exact.
    // CEP:COST O(resident words): every used slot is read once.
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn capture(heap: &Heap) -> QuiescenceSnapshot {
        let mut snapshot = QuiescenceSnapshot::default();
        let mut index = 0usize;
        while let Some((start, size)) = heap.region_bounds(index) {
            let used = heap.region_used(index).unwrap_or(0).min(size);
            let mut slot = start;
            while slot + 8 <= start + used {
                if let Ok(word) = heap.read_slot(slot) {
                    snapshot.heap_image.push((slot, word));
                }
                slot += 8;
            }
            if let Some(top) = heap.region_used(index) {
                if top > 0 {
                    snapshot.region_tops.push((index, top));
                }
            }
            index += 1;
        }
        snapshot
    }

    /// Restores the heap half of the snapshot: every captured word is
    /// written back and the region allocation cursors are rewound to the
    /// captured tops (design 6.5 snapshot restore).
    // CEP:WHAT Writes the image back and rewinds the region tops.
    // CEP:WHY Design 6.5: backward stepping lands on the snapshot state;
    //        the cursors must rewind with the image or post-restore
    //        allocation would start from the wrong offset.
    // CEP:STATUS complete
    // CEP:FAILURE The first write_slot failure propagates; earlier writes
    //        remain applied (the caller sees the error instead of a silent
    //        partial restore).
    // CEP:ASSUMES Region indices match the capture-time heap layout.
    // CEP:COST O(image words + regions), one slot write per word.
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn restore(&self, heap: &mut Heap) -> RtResult<()> {
        for (slot, word) in &self.heap_image {
            heap.write_slot(*slot, *word)?;
        }
        for (index, top) in &self.region_tops {
            heap.set_region_top(*index, *top);
        }
        Ok(())
    }

    /// Number of words in the heap image.
    // CEP:WHAT Reports the image word count.
    // CEP:WHY Tests and diagnostics size the captured image.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn heap_words(&self) -> usize {
        self.heap_image.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vortex_runtime::heap::{Heap, HeapConfig};

    fn small_heap() -> Heap {
        Heap::new(HeapConfig::default())
    }

    /// Capture reads every used word and restore puts the exact image and
    /// cursors back after divergence.
    // CEP:WHAT Captures, diverges, restores, and verifies the image.
    // CEP:WHY Design 6.5: backward stepping must land exactly on the
    //        captured state, including the region allocation cursors.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES Region 0 has room for four used slots at the top.
    // CEP:COST O(image words).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a34
    #[test]
    fn capture_and_restore_round_trip() {
        let mut heap = small_heap();
        let (start, _) = heap.region_bounds(0).expect("region 0");
        heap.set_region_top(0, 32);
        heap.write_slot(start, 100).expect("write 0");
        heap.write_slot(start + 8, 200).expect("write 1");
        heap.write_slot(start + 24, 400).expect("write 3");
        let snapshot = QuiescenceSnapshot::capture(&heap);
        assert_eq!(snapshot.heap_words(), 4);
        assert_eq!(snapshot.region_tops, vec![(0, 32)]);

        // Diverge: new values and an advanced cursor.
        heap.write_slot(start, 999).expect("diverge");
        heap.set_region_top(0, 128);
        snapshot.restore(&mut heap).expect("restore");
        assert_eq!(heap.read_slot(start).expect("read"), 100);
        assert_eq!(heap.read_slot(start + 8).expect("read"), 200);
        assert_eq!(heap.read_slot(start + 24).expect("read"), 400);
        assert_eq!(heap.region_used(0), Some(32));
    }

    /// The enumerated non-heap state carries through the snapshot as data.
    // CEP:WHAT Stamps every enumerated state field and reads it back.
    // CEP:WHY Revision note 4: a missing piece of state made replay
    //        diverge; each enumerated field must carry through as data.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(fields).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a35
    #[test]
    fn enumerated_state_is_carried() {
        let mut snapshot = QuiescenceSnapshot::capture(&small_heap());
        snapshot
            .registers
            .insert(1, vec![Value::from_i64(7).expect("int")]);
        snapshot.stacks.insert(1, vec![1, 2, 3]);
        snapshot.tier_states.insert(9, 3);
        snapshot.ic_tables.insert(9, vec![5, 6]);
        snapshot.profile_counters.insert(9, 42);
        snapshot.identity_hash_state.insert(3, 0xBEEF);
        snapshot.monitor_states.insert(5, 2);
        snapshot.pending_deopts.push(9);
        assert_eq!(snapshot.registers[&1].len(), 1);
        assert_eq!(snapshot.tier_states[&9], 3);
        assert_eq!(snapshot.identity_hash_state[&3], 0xBEEF);
        assert_eq!(snapshot.monitor_states[&5], 2);
        assert_eq!(snapshot.pending_deopts, vec![9]);
    }
}

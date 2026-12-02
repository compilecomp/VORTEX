// CEP:FILE crates/vortex-t0/src/alloc.rs
// CEP:WHAT T0 allocation: TLAB fast path with region tiling, reclamation
//        of untouched TLAB carves, and the documented heap growth cap,
//        plus integer boxing (T0 design 6.4, GC design 6.3-6.4).
// CEP:WHY A 1 KiB refill that strands a fresh 64 KiB region wastes ~64x
//        memory and caps small-object counts; tiling the next buffer
//        inside the retired buffer's region and rewinding untouched
//        carves keeps RSS proportional to live data.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Trap::OutOfMemory when no region is available under the
//        documented growth cap; no other failure mode.
// CEP:ASSUMES Requested sizes are 8-byte aligned; the model heap is
//        single-threaded.
// CEP:COST O(1) fast path; O(region cards) on a region handout.
// CEP:EVIDENCE cargo test -p vortex-t0
//! T0 allocation and integer boxing.

use crate::interp::Interp;
use vortex_nv1::Value;
use vortex_runtime::{RtResult, Trap, HEADER_SIZE};

/// Refill size of one TLAB carve (GC design 6.4 model size).
const TLAB_REFILL_BYTES: usize = 1024;

impl Interp {
    /// Allocates zeroed bytes from the TLAB, carving a new buffer when it
    /// is exhausted. Refill tiles the next buffer inside the region of the
    /// retired buffer before taking a fresh region, and an untouched carve
    /// is rewound into its region (stranded-region reclamation), so a
    /// 1 KiB refill no longer strands a fresh 64 KiB region.
    // CEP:WHAT Fast-path bump allocation with tiling refill and reclamation.
    // CEP:WHY NV-P01: allocation must be one increment on the fast path;
    //        GC-design region reclamation bounds memory waste.
    // CEP:STATUS complete
    // CEP:FAILURE Trap::OutOfMemory when the growth cap is reached or no
    //            region can hold the request.
    // CEP:ASSUMES total is 8-byte aligned.
    // CEP:COST O(1) fast path; O(region cards) on a region handout.
    // CEP:ID: JIT-a369
    // CEP:EVIDENCE cargo test -p vortex-t0
    pub(crate) fn alloc_bytes(&mut self, total: usize) -> RtResult<usize> {
        if let Some(t) = self.tlab.as_mut() {
            if let Some(off) = t.try_allocate(total) {
                self.heap.set_object_size(off, total as u32)?;
                return Ok(off);
            }
        }
        let want = total.max(TLAB_REFILL_BYTES);
        // Tile the refill inside the retired buffer's region: consecutive
        // carves advance the region top, so the region is fully used
        // before any fresh region is consumed.
        if let Some(region) = self.tlab.as_ref().map(|t| t.region) {
            if let Ok(mut t) = self.heap.take_tlab(region, want) {
                if let Some(off) = t.try_allocate(total) {
                    self.heap.set_object_size(off, total as u32)?;
                    self.tlab = Some(t);
                    return Ok(off);
                }
                // Untouched carve: return the span to its region instead
                // of stranding it behind an unusable buffer.
                let _ = self.heap.rewind_tlab(&t);
            }
        }
        // Growth-policy cap: at most HeapConfig::default().max_regions
        // (256) model regions of 64 KiB, i.e. a 16 MiB model-heap
        // ceiling; exhaustion beyond the cap returns Trap::OutOfMemory
        // (Law 6: bounded failure, no unbounded growth).
        let region = self
            .heap
            .take_young_region(vortex_runtime::HeapConfig::default().max_regions)?;
        let mut t = self.heap.take_tlab(region, want)?;
        let off = t.try_allocate(total).ok_or(Trap::OutOfMemory)?;
        self.heap.set_object_size(off, total as u32)?;
        self.tlab = Some(t);
        Ok(off)
    }

    /// Boxes an out-of-range integer into a heap object.
    // CEP:WHAT Allocates an integer box and returns its reference value.
    // CEP:WHY NV-1 overflow policy: boxed integers use the reference
    //        category with the header marking the representation.
    // CEP:STATUS complete
    // CEP:FAILURE Trap::OutOfMemory when the heap cannot grow under the cap.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-t0
    pub(crate) fn box_int(&mut self, x: i64) -> RtResult<Value> {
        let off = self.alloc_bytes(HEADER_SIZE + 8)?;
        self.heap.set_mark_word(off, x as u64)?;
        self.heap.set_klass_word(off, 1)?;
        Value::from_heap_ref(off as u64).map_err(|_| Trap::BadReference { offset: off as u64 })
    }
}

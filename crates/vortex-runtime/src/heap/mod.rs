// CEP:FILE crates/vortex-runtime/src/heap.rs
// CEP:WHAT The region-based heap model: object headers, bump-pointer
//        allocation with TLABs, humongous allocation, the card table, and
//        NV-1 heap-relative references (GC design 6.3-6.5).
// CEP:WHY The collector and the interpreter share one address model where
//        references are 48-bit byte offsets from the arena base, keeping
//        values valid under relocation without native pointers.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Allocation returns Trap::OutOfMemory after failed expansion;
//        reference decode returns Trap::BadReference outside the arena.
// CEP:ASSUMES Arena size fits a 48-bit offset window; objects are
//        8-byte aligned; headers are 24 bytes.
// CEP:COST Allocation O(1) on the fast path; card decode O(1).
// CEP:EVIDENCE cargo test -p vortex-runtime
//! Heap object model and allocation.

mod regions;

use crate::trap::{RtResult, Trap};

/// Region kind (GC design 6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegionKind {
    /// Bump-allocated young regions, collected by copying.
    Young,
    /// Promoted or long-lived objects.
    Old,
    /// Contiguous runs for objects larger than half a region.
    Humongous,
    /// Available for allocation.
    Free,
}

/// Card table entry values (GC design 6.3).
pub const CARD_YOUNG: u8 = 0;
/// Card table entry: old generation.
pub const CARD_OLD: u8 = 1;
/// Card table entry: humongous run.
pub const CARD_HUMONGOUS: u8 = 2;
/// Card table entry: free region.
pub const CARD_FREE: u8 = 3;
/// Card table entry: contains an old-to-young pointer.
pub const CARD_DIRTY: u8 = 4;

/// Card size in bytes.
pub const CARD_SIZE: usize = 512;
/// Object header size in bytes (mark_word, klass, size+flags).
pub const HEADER_SIZE: usize = 24;
/// Object alignment in bytes.
pub const ALIGN: usize = 8;
/// Reserved page at the arena base so offsets are never zero (NV-1 3.1).
pub const ARENA_BASE_RESERVE: usize = 4096;
/// Header flag: the object was relocated; mark_word holds the new offset.
pub const FLAG_FORWARDED: u8 = 0x01;
/// Header flag: the object holds a finalizer.
pub const FLAG_FINALIZABLE: u8 = 0x02;

/// One heap region.
#[derive(Debug, Clone, Copy)]
pub struct Region {
    /// First byte offset of the region in the arena.
    pub start: usize,
    /// Region size in bytes.
    pub size: usize,
    /// Current role.
    pub kind: RegionKind,
    /// Bump-pointer allocation top inside the region.
    pub top: usize,
}

impl Region {
    /// Bytes between the allocation top and the region end.
    // CEP:WHAT Reports the free tail of a region.
    // CEP:WHY TLAB fast-path allocation needs the remaining size.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES top <= size.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime
    pub fn remaining(&self) -> usize {
        self.size.saturating_sub(self.top)
    }
}

/// A thread-local allocation buffer (GC design 6.4).
#[derive(Debug, Clone, Copy)]
pub struct Tlab {
    /// Region the buffer belongs to.
    pub region: usize,
    /// Next allocation offset in the arena.
    pub top: usize,
    /// End of this thread's buffer in the arena.
    pub end: usize,
}

impl Tlab {
    /// Fast-path allocation when the buffer holds `size` bytes.
    // CEP:WHAT Bump-pointer allocation inside the buffer.
    // CEP:WHY NV-P01: allocation must be one increment on the hot path.
    // CEP:STATUS complete
    // CEP:FAILURE None when the buffer is exhausted.
    // CEP:ASSUMES size is 8-byte aligned.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime
    pub fn try_allocate(&mut self, size: usize) -> Option<usize> {
        if self.top + size > self.end {
            return None;
        }
        let obj = self.top;
        self.top += size;
        Some(obj)
    }
}

/// The arena-backed heap.
pub struct Heap {
    /// Backing byte arena; offsets are NV-1 heap-relative references.
    data: Vec<u8>,
    /// Regions partitioning the arena.
    regions: Vec<Region>,
    /// Indices of free regions, in allocation preference order.
    free: Vec<usize>,
    /// Card table: one byte per CARD_SIZE bytes of arena.
    cards: Vec<u8>,
    /// Configured region size.
    region_size: usize,
}

/// Heap construction parameters.
#[derive(Debug, Clone, Copy)]
pub struct HeapConfig {
    /// Number of regions to commit at startup.
    pub initial_regions: usize,
    /// Region size in bytes.
    pub region_size: usize,
    /// Maximum regions the heap may grow to.
    pub max_regions: usize,
}

impl Default for HeapConfig {
    // CEP:WHAT Provides model heap defaults sized for tests.
    // CEP:WHY Production sizes (4 MiB regions) would allocate gigabytes in
    //        a unit-test process; defaults are documented model sizes.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime
    fn default() -> HeapConfig {
        HeapConfig {
            initial_regions: 8,
            region_size: 64 * 1024,
            max_regions: 256,
        }
    }
}

impl Heap {
    /// Builds a heap: commits regions, zeroes the card table.
    // CEP:WHAT Initializes regions and the card table.
    // CEP:WHY GC 6.15: heap initialization is O(|heap|) metadata zeroing.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; the arena is a fixed allocation.
    // CEP:ASSUMES None.
    // CEP:COST O(|heap|).
    // CEP:EVIDENCE cargo test -p vortex-runtime
    pub fn new(config: HeapConfig) -> Heap {
        // NV-1 3.1 reserves offset zero as the invalid reference; the arena
        // begins after a reserved page so no object can sit at offset 0.
        let base = ARENA_BASE_RESERVE;
        let size = base + config.initial_regions * config.region_size;
        let mut regions = Vec::with_capacity(config.initial_regions);
        for i in 0..config.initial_regions {
            regions.push(Region {
                start: base + i * config.region_size,
                size: config.region_size,
                kind: RegionKind::Free,
                top: 0,
            });
        }
        Heap {
            data: vec![0u8; size],
            regions,
            free: (0..config.initial_regions).rev().collect(),
            cards: vec![CARD_FREE; size / CARD_SIZE],
            region_size: config.region_size,
        }
    }

    /// The arena size in bytes.
    // CEP:WHAT Reports the committed arena size.
    // CEP:WHY Tests and the AOT snapshot need the window.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime
    pub fn arena_size(&self) -> usize {
        self.data.len()
    }
}

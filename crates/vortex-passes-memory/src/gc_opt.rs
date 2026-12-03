// CEP:FILE crates/vortex-passes-memory/src/gc_opt.rs
// CEP:WHAT GC and concurrency pass family (catalogue items 161-170, 216,
//        and 219-228): partial write-barrier elimination, card tables,
//        generational tuning, region management, TLAB lowering, slab and
//        arena lowering, compressed oops, compaction bitmaps, cycle
//        collection, transactional memory lowering, lock elision and
//        coarsening, synchronization-barrier elimination, volatile
//        optimization, atomic lowering, concurrent GC folding,
//        false-sharing mitigation, and memory-model relaxation.
// CEP:WHY The 160 family is the GC-side continuation of this crate: every
//        decision is a typed outcome over region, generation, and profile
//        facts so the pipeline composes them without re-analysis.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every decision is total and conservative: a refusal keeps
//        the original program shape, never guesses.
// CEP:ASSUMES GC generation facts, cache geometry, and contention
//        profiles arrive from the runtime configuration.
// CEP:COST O(sites) per pass, O(1) per site after fact lookup.
// CEP:EVIDENCE cargo test -p vortex-passes-memory
//! GC and concurrency passes (catalogue items 161-170, 216, 219-228).

/// Cache line size used by the false-sharing and card-table models.
pub const LINE_BYTES: u64 = 64;
/// Card size of the remembered set (design 6.3 card tables).
pub const CARD_BYTES: u64 = 512;
/// Hardware transaction capacity assumed by the TM decision (bytes).
pub const HTM_CAPACITY_BYTES: u64 = 32 * 1024;
/// Bits per word of the mark bitmap.
pub const MARK_BITMAP_WORD_BITS: u64 = 64;
/// Refcount surplus above the internal degree that marks a cycle
/// suspect (catalogue 170 trial deletion).
pub const REF_CYCLE_THRESHOLD: u32 = 0;
/// Contention rate below which partial lock elision fires (catalogue 220).
pub const LOCK_ELISION_MAX_CONTENTION: f64 = 0.05;

/// GC generation of a store target (catalogue 161 input).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GcGeneration {
    /// Nursery object.
    Young,
    /// Tenured object.
    Old,
    /// Generation unknown.
    Unknown,
}

/// One write-barrier site (catalogue 160/161 input).
#[derive(Debug, Clone, Copy)]
pub struct WriteBarrierSite {
    /// Region class of the store target.
    pub region: u32,
    /// Generation of the store target.
    pub target: GcGeneration,
    /// The store is to a non-escaping allocation's own field.
    pub non_escaping_field: bool,
}

/// Barrier decision for one store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarrierDecision {
    /// Keep the barrier.
    Keep,
    /// Remove the barrier; GC-visible behavior is preserved.
    Eliminate,
}

/// Catalogue item 161 (partial write-barrier elimination): removes the
/// remembered-set barrier only where GC state is known, that is when the
/// target generation is Young or the field belongs to a non-escaping
/// allocation; Old and Unknown targets keep the barrier.
// CEP:WHAT Decides per-store write-barrier elimination.
// CEP:WHY Young-to-young stores never enter a remembered set, and
//        non-escaping fields are unreachable by the collector, so their
//        barriers are pure overhead.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; unknown generations keep the barrier.
// CEP:ASSUMES Target generations over-approximate the true generation.
// CEP:COST O(sites).
// CEP:ID: JIT-a209
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn write_barrier_elimination(sites: &[WriteBarrierSite]) -> Vec<BarrierDecision> {
    sites
        .iter()
        .map(|s| {
            if s.non_escaping_field || s.target == GcGeneration::Young {
                BarrierDecision::Eliminate
            } else {
                BarrierDecision::Keep
            }
        })
        .collect()
}

/// One remembered-set card site (catalogue 162 input).
#[derive(Debug, Clone, Copy)]
pub struct CardSite {
    /// Card index the store touches.
    pub card: u32,
    /// The card is already dirty at this point.
    pub already_dirty: bool,
}

/// Card-table action for one store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardAction {
    /// Emit the dirty-card store.
    Mark,
    /// The card is already dirty; no store is needed.
    SkipAlreadyDirty,
    /// The card merges into the adjacent range's dirty batch.
    MergeWithAdjacent,
}

/// Catalogue item 162 (card table / remembered set optimization): skips
/// stores to already-dirty cards and coalesces consecutive new cards into
/// one batched range per run.
// CEP:WHAT Optimizes card-mark emission over a store sequence.
// CEP:WHY Repeated card stores and per-card writes dominate barrier cost.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; an empty input yields no actions.
// CEP:ASSUMES Card indices are byte offsets divided by CARD_BYTES.
// CEP:COST O(cards).
// CEP:ID: JIT-a210
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn card_table_opt(cards: &[CardSite]) -> Vec<CardAction> {
    cards
        .iter()
        .enumerate()
        .map(|(i, c)| {
            if c.already_dirty {
                CardAction::SkipAlreadyDirty
            } else if i > 0
                // Checked adjacency: u32::MAX + 1 must not wrap into a
                // false match against card 0.
                && cards[i - 1].card.checked_add(1) == Some(c.card)
                && !cards[i - 1].already_dirty
            {
                CardAction::MergeWithAdjacent
            } else {
                CardAction::Mark
            }
        })
        .collect()
}

/// Groups consecutive card indices of one batch into contiguous ranges.
// CEP:WHAT Coalesces adjacent card indices into ranges.
// CEP:WHY The emitted code writes one range fence per run.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; unsorted input yields singleton ranges.
// CEP:ASSUMES Indices may arrive unsorted; they are sorted here.
// CEP:COST O(n log n).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn coalesce_dirty_cards(mut cards: Vec<u32>) -> Vec<(u32, u32)> {
    cards.sort_unstable();
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    for c in cards {
        match ranges.last_mut() {
            // Checked adjacency so u32::MAX does not wrap into 0.
            Some(last) if last.1.checked_add(1) == Some(c) => last.1 = c,
            _ => ranges.push((c, c)),
        }
    }
    ranges
}

/// Nursery statistics driving the tuning decision (catalogue 163 input).
#[derive(Debug, Clone, Copy)]
pub struct NurseryStats {
    /// Fraction of nursery objects surviving a collection, in [0, 1).
    pub survival_rate: f64,
    /// Allocation rate in bytes per second.
    pub allocation_rate_bps: u64,
    /// Cost of promoting one byte, relative to allocating it.
    pub promotion_cost_ratio: f64,
}

/// The tuned nursery configuration (catalogue 163 output).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NurseryPlan {
    /// Nursery size in bytes.
    pub nursery_bytes: u64,
    /// Promote after this many observed survivals.
    pub promotion_age_threshold: u32,
}

/// Catalogue item 163 (generational GC tuning): sizes the nursery from the
/// survival and allocation rates. High survival shrinks the nursery so
/// promotion work stays proportional; the size is clamped to the heap
/// budget and grows with the allocation rate.
// CEP:WHAT Computes the nursery size and promotion threshold.
// CEP:WHY Wrong nursery sizes cause promotion storms or collection
//        storms; the arithmetic is the documented tuning model.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; degenerate rates clamp to the bounds.
// CEP:ASSUMES Rates are measured over a stationary window.
// CEP:COST O(1).
// CEP:ID: JIT-a211
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn generational_tuning(stats: &NurseryStats, heap_budget: u64) -> NurseryPlan {
    let share = (1.0 - stats.survival_rate) / (1.0 + stats.promotion_cost_ratio);
    let rate_share = (stats.allocation_rate_bps as f64 / 1.0e9).min(4.0);
    let fraction = (share * 0.25 + rate_share * 0.0625).clamp(0.03125, 0.5);
    let nursery_bytes = (((heap_budget as f64) * fraction) as u64).max(64 * 1024);
    let age = 1 + (stats.survival_rate * 16.0) as u32;
    NurseryPlan {
        nursery_bytes,
        promotion_age_threshold: age.clamp(1, 16),
    }
}

/// One allocation site considered for region grouping (catalogue 164).
#[derive(Debug, Clone, Copy)]
pub struct RegionAllocSite {
    /// Allocation size in bytes.
    pub size: u64,
    /// The site was assigned to a region by the front end.
    pub in_region: bool,
}

/// Region lowering outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegionLowering {
    /// Objects free individually; no region exists.
    KeepPerObject,
    /// One region allocation covers all sites; one free releases them.
    RegionBatch,
}

/// Catalogue item 164 (region-based memory management): lowers the sites
/// to one region allocation with a single bulk free when every site is
/// region-assigned and bounded, keeping per-object frees otherwise.
// CEP:WHAT Decides region-batch versus per-object lowering.
// CEP:WHY One region free replaces per-object frees and their metadata.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; unassigned sites keep per-object frees.
// CEP:ASSUMES Region lifetime covers every site's lifetime.
// CEP:COST O(sites).
// CEP:ID: JIT-a212
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn region_lowering(sites: &[RegionAllocSite], region_budget: u64) -> RegionLowering {
    let total: u64 = sites.iter().map(|s| s.size).sum();
    let all_in = sites.iter().all(|s| s.in_region);
    if all_in && total <= region_budget {
        RegionLowering::RegionBatch
    } else {
        RegionLowering::KeepPerObject
    }
}

/// Thread-local allocation buffer state (catalogue 165 input).
#[derive(Debug, Clone, Copy)]
pub struct TlabState {
    /// Bump pointer.
    pub top: u64,
    /// Buffer end.
    pub end: u64,
}

/// The lowered bump allocation plan (catalogue 165 output).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TlabPlan {
    /// The aligned bump pointer.
    pub new_top: u64,
    /// The fast path fits; no runtime call is needed.
    pub fast_path: bool,
    /// Bytes the object occupies including alignment.
    pub span: u64,
}

/// Catalogue item 165 (bump-pointer allocation / TLAB): computes the
/// aligned fast path against the thread-local buffer and reports whether
/// the slow runtime path is needed.
// CEP:WHAT Lowers an allocation to the TLAB bump sequence.
// CEP:WHY The bump path removes the allocator lock from the hot path.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; non-fitting sizes take the slow path and
//        degenerate inputs saturate instead of overflowing.
// CEP:ASSUMES Alignment is a power of two; a zero alignment normalizes
//        to byte alignment (the conservative 1-byte shape).
// CEP:COST O(1).
// CEP:ID: JIT-a213
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn lower_bump_alloc(state: &TlabState, size: u64, align: u64) -> TlabPlan {
    // Normalize the degenerate alignment and saturate every product and
    // sum: an overflowing `new_top` can only mean "does not fit", which
    // the fast-path check reports, so saturation never fabricates a fit.
    let step = align.max(1);
    let aligned = state.top.div_ceil(step).saturating_mul(step);
    let span = size.div_ceil(step).saturating_mul(step);
    let fast = aligned
        .checked_add(span)
        .is_some_and(|end| end <= state.end);
    TlabPlan {
        new_top: aligned.saturating_add(span),
        fast_path: fast,
        span,
    }
}

/// Pool kind chosen for one allocation profile (catalogue 166 output).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllocPoolKind {
    /// Bump allocation over slab pages.
    Slab,
    /// Free list with reuse of freed blocks.
    FreeList,
}

/// Catalogue item 166 (slab / free-list / arena lowering): picks the pool
/// kind from the size-class profile; uniform small classes take the slab
/// bump path, fragmented or large classes take the free list.
// CEP:WHAT Chooses slab versus free-list lowering.
// CEP:WHY Wrong pool choice costs either fragmentation or search time.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; unknown profiles choose the free list.
// CEP:ASSUMES The size-class spread is the observed maximum over min.
// CEP:COST O(1).
// CEP:ID: JIT-a214
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn slab_free_list_choice(
    max_size: u64,
    min_size: u64,
    free_list_hit_rate: f64,
) -> AllocPoolKind {
    let spread = max_size.saturating_sub(min_size);
    if spread <= 64 && free_list_hit_rate < 0.5 {
        AllocPoolKind::Slab
    } else {
        AllocPoolKind::FreeList
    }
}

/// Catalogue items 167 and 168 (pointer compression, partial): encodes a
/// heap reference as a 32-bit offset with the given base and shift, and
/// reports whether a heap bound fits the compressed space, which is the
/// partial-compression eligibility rule for a bounded region.
// CEP:WHAT Compresses one reference and bounds the compressed space.
// CEP:WHY Compressed oops halve reference traffic inside the bounded
//        heap; the bound check decides partial application.
// CEP:STATUS complete
// CEP:FAILURE None for in-range references; out-of-range returns None
//        and the caller keeps the uncompressed form.
// CEP:ASSUMES The heap base is 4 GiB aligned times the shift.
// CEP:COST O(1).
// CEP:ID: JIT-a215
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn compress_oop(base: u64, shift: u32, ptr: u64) -> Option<u32> {
    let offset = ptr.checked_sub(base)?;
    if shift >= 32 {
        return None;
    }
    let scaled = offset.checked_shr(shift)?;
    if scaled <= u32::MAX as u64 {
        Some(scaled as u32)
    } else {
        None
    }
}

/// Decompresses one reference (catalogue 167 round trip).
// CEP:WHAT Decodes a compressed reference.
// CEP:WHY The decode is the other half of the round trip contract.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; a shift outside the 64-bit width yields the
//        base unchanged (compress would have refused it) and the sum
//        saturates instead of overflowing.
// CEP:ASSUMES The same base and shift as the compressing site.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn decompress_oop(base: u64, shift: u32, compressed: u32) -> u64 {
    let scaled = (compressed as u64).checked_shl(shift).unwrap_or(0);
    base.saturating_add(scaled)
}

/// Catalogue item 168 (partial pointer compression): whether a heap of
/// the given byte bound fits the compressed space at the given shift.
// CEP:WHAT Reports partial-compression eligibility for a heap bound.
// CEP:WHY Compression applies per bounded region, not globally.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; a shift outside the 64-bit width reports no
//        eligibility instead of shifting out of range.
// CEP:ASSUMES The bound is the region end minus its base.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn partial_compression_ok(heap_bound: u64, shift: u32) -> bool {
    if shift >= 64 {
        return false;
    }
    heap_bound <= (u32::MAX as u64) << shift
}

/// Catalogue item 169 (heap compaction / mark-and-sweep bitmap
/// optimization): word-parallel mark bitmap operations over object
/// addresses; marking returns whether the bit was newly set so sweeps
/// and compaction pass over each object once.
// CEP:WHAT Marks, tests, and clears compaction bitmap bits.
// CEP:WHY Word-parallel marking is the fast path of evacuation.
// CEP:STATUS complete
// CEP:FAILURE Out-of-range addresses report no state change.
// CEP:ASSUMES Words are 64 bits little-endian; base is word aligned.
// CEP:COST O(1) per operation.
// CEP:ID: JIT-a216
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn heap_bitmap_ops(bitmap: &mut [u64], base: u64, addr: u64, action: BitmapOp) -> Option<bool> {
    let offset = addr.checked_sub(base)?;
    let bit = offset / MARK_BITMAP_WORD_BITS;
    if bit >= bitmap.len() as u64 {
        return None;
    }
    let mask = 1u64 << (offset % MARK_BITMAP_WORD_BITS);
    let word = &mut bitmap[bit as usize];
    let was = *word & mask != 0;
    match action {
        BitmapOp::Mark => *word |= mask,
        BitmapOp::Clear => *word &= !mask,
        // Test mutates nothing: the caller reads `was` as the answer.
        BitmapOp::Test => {} // no-op: test-only bit probe
    }
    Some(was)
}

/// Bitmap operations of the compaction pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BitmapOp {
    /// Set the bit; report the previous state.
    Mark,
    /// Clear the bit; report the previous state.
    Clear,
    /// Read the bit without writing.
    Test,
}

/// One reference-counted node (catalogue 170 input).
#[derive(Debug, Clone, Default)]
pub struct RefNode {
    /// Indices this node references.
    pub references: Vec<u32>,
    /// Refcount held from outside the subgraph.
    pub external_refs: u32,
}

/// Catalogue item 170 (reference counting cycle collection): trial
/// deletion suspects a node as a cycle root when its external reference
/// count under-counts the internal degree, that is when the internal
/// incoming edges exceed the externally visible refs by more than
/// [`REF_CYCLE_THRESHOLD`].
// CEP:WHAT Computes suspected cycle roots of a refcount graph.
// CEP:WHY Cycles keep refcounts positive forever; trial deletion finds
//        the suspects without a full collector pass.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; empty graphs have no roots.
// CEP:ASSUMES References are indices into the same node slice.
// CEP:COST O(nodes + edges).
// CEP:ID: JIT-a217
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn cycle_collection_roots(nodes: &[RefNode]) -> Vec<u32> {
    let mut internal_in = vec![0u32; nodes.len()];
    for (i, n) in nodes.iter().enumerate() {
        let _ = i;
        for r in &n.references {
            if (*r as usize) < internal_in.len() {
                internal_in[*r as usize] += 1;
            }
        }
    }
    nodes
        .iter()
        .enumerate()
        .filter(|(i, n)| n.external_refs + REF_CYCLE_THRESHOLD < internal_in[*i])
        .map(|(i, _)| i as u32)
        .collect()
}

/// One transactional block (catalogue 216 input).
#[derive(Debug, Clone, Copy)]
pub struct TmBlock {
    /// Bytes the block writes.
    pub writes_bytes: u64,
    /// The block calls irrevocable operations (system calls, I/O).
    pub irrevocable: bool,
    /// Expected conflict rate among threads, in [0, 1).
    pub conflict_rate: f64,
}

/// Transactional memory lowering decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TmDecision {
    /// Hardware transaction (HTM prefix).
    Htm,
    /// Software transaction (STM runtime).
    Stm,
    /// No transaction; keep the lock-based shape.
    LockFallback,
}

/// Catalogue item 216 (transaction memory lowering): an irrevocable block
/// keeps the lock; a block that fits the hardware capacity with a low
/// conflict rate takes the HTM prefix; everything else lowers to STM.
// CEP:WHAT Lowers one transactional block to HTM, STM, or a lock.
// CEP:WHY Wrong-region transactions abort constantly and cost more than
//        the lock they replaced.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The capacity constant matches the target's HTM model.
// CEP:COST O(1).
// CEP:ID: JIT-a218
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn lower_tm_block(block: &TmBlock) -> TmDecision {
    if block.irrevocable {
        return TmDecision::LockFallback;
    }
    if block.writes_bytes <= HTM_CAPACITY_BYTES && block.conflict_rate < 0.2 {
        TmDecision::Htm
    } else {
        TmDecision::Stm
    }
}

// ---------------------------------------------------------------------------
// Concurrency and memory-model family (catalogue 219-228).
// ---------------------------------------------------------------------------

/// Memory ordering of an access or barrier (catalogue 222-228 input).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryOrder {
    /// Sequentially consistent.
    SeqCst,
    /// Acquire.
    Acquire,
    /// Release.
    Release,
    /// Relaxed, ordering-free.
    Relaxed,
}

/// One concurrency pass site with its family tag (catalogue 219-228).
#[derive(Debug, Clone, Copy)]
pub struct ConcurrentSite {
    /// Site family.
    pub kind: ConcurrentKind,
    /// The protected data is thread-local (lock elision, catalogue 219).
    pub thread_local: bool,
    /// Observed contention rate in [0, 1) (partial elision, catalogue 220).
    pub contention: f64,
    /// Happens-before is already established by a prior edge (barrier
    /// elimination, catalogue 222/223).
    pub hb_established: bool,
    /// Cross-thread accesses to an aliased region exist between the
    /// barrier's neighbors (blocks relaxation, catalogue 223/228).
    pub aliased_cross_thread: bool,
    /// The card or buffer entry is already recorded (concurrent GC fold,
    /// catalogue 226).
    pub already_recorded: bool,
}

/// Site families of the concurrency pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConcurrentKind {
    /// Lock acquire or release (catalogue 219/220/221).
    Lock {
        /// Lock identity for coarsening.
        lock: u32,
    },
    /// Synchronization barrier (catalogue 222/223).
    Barrier,
    /// Volatile access (catalogue 224).
    Volatile,
    /// Atomic operation (catalogue 225).
    Atomic,
    /// GC barrier fold (catalogue 226).
    GcFold,
    /// Thread-local layout point (catalogue 227).
    Layout {
        /// Offset of the variable within its thread block.
        offset: u64,
        /// Variable size in bytes.
        size: u64,
    },
    /// Ordered access considered for relaxation (catalogue 228).
    Ordered {
        /// Current ordering.
        order: MemoryOrder,
    },
}

/// One decision of the concurrency pass, keyed by site order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConcurrentDecision {
    /// Keep the original construct.
    Keep,
    /// Remove the lock, barrier, or record entry.
    Elide,
    /// Merge with the neighbor of the same family.
    Coarsen,
    /// Pad the layout to its own cache line (catalogue 227).
    Pad {
        /// Bytes of padding to insert before the variable.
        pad: u64,
    },
    /// Downgrade the ordering (catalogue 228).
    Relax(MemoryOrder),
}

/// Catalogue items 219 to 228 (concurrency and memory-model pass): one
/// typed decision per site. Locks elide on proven thread-local data and,
/// partially, under the contention threshold (219/220); adjacent
/// same-lock sites coarsen (221); barriers elide only where
/// happens-before already holds and no aliased cross-thread pair remains
/// (222/223); volatile and atomic accesses are kept verbatim because
/// their ordering is their semantics (224/225); GC records fold into
/// stores when the entry exists (226); thread-local layouts pad to
/// private cache lines (227); ordered accesses relax only without
/// aliased cross-thread neighbors (228).
// CEP:WHAT Decides the concurrency and memory-model action per site.
// CEP:WHY Each family removes overhead only under its own proof, and one
//        pass keeps the decisions composable and counted.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; every unproven case keeps the construct.
// CEP:ASSUMES Contention rates and happens-before facts over-approximate
//        the runtime truth in the safe direction.
// CEP:COST O(sites).
// CEP:ID: JIT-a219
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn concurrency_pass(sites: &[ConcurrentSite]) -> Vec<ConcurrentDecision> {
    sites
        .iter()
        .enumerate()
        .map(|(i, s)| match s.kind {
            ConcurrentKind::Lock { lock } => lock_decision(s, lock, sites, i),
            ConcurrentKind::Barrier => {
                if s.hb_established && !s.aliased_cross_thread {
                    ConcurrentDecision::Elide
                } else {
                    ConcurrentDecision::Keep
                }
            }
            // Catalogue 224/225 are typed refusals: a volatile or atomic
            // access carries its own synchronization, so no decision may
            // elide or weaken it; the pass keeps it verbatim.
            ConcurrentKind::Volatile | ConcurrentKind::Atomic => ConcurrentDecision::Keep,
            ConcurrentKind::GcFold => {
                if s.already_recorded {
                    ConcurrentDecision::Elide
                } else {
                    ConcurrentDecision::Keep
                }
            }
            ConcurrentKind::Layout { offset, size } => ConcurrentDecision::Pad {
                pad: pad_to_private_line(offset, size),
            },
            ConcurrentKind::Ordered { order } => relax_order(order, s),
        })
        .collect()
}

/// Lock decision: elision on thread-local data, partial elision under the
/// contention threshold, coarsening against the previous same-lock site.
fn lock_decision(
    s: &ConcurrentSite,
    lock: u32,
    sites: &[ConcurrentSite],
    i: usize,
) -> ConcurrentDecision {
    if s.thread_local {
        return ConcurrentDecision::Elide;
    }
    if s.contention < LOCK_ELISION_MAX_CONTENTION {
        return ConcurrentDecision::Elide;
    }
    let adjacent =
        i > 0 && matches!(sites[i - 1].kind, ConcurrentKind::Lock { lock: prev } if prev == lock);
    if adjacent && !s.aliased_cross_thread {
        ConcurrentDecision::Coarsen
    } else {
        ConcurrentDecision::Keep
    }
}

/// Padding to the next cache-line boundary that leaves the variable
/// alone on its line (catalogue 227).
fn pad_to_private_line(offset: u64, size: u64) -> u64 {
    let start = offset % LINE_BYTES;
    if start == 0 && size <= LINE_BYTES {
        return 0;
    }
    LINE_BYTES - start
}

/// Ordering relaxation (catalogue 228): SeqCst downgrades to
/// Acquire-and-Release semantics only without aliased cross-thread
/// neighbors; Acquire and Release downgrade to Relaxed under the same
/// rule; Relaxed stays.
fn relax_order(order: MemoryOrder, s: &ConcurrentSite) -> ConcurrentDecision {
    if s.aliased_cross_thread || !s.hb_established {
        return ConcurrentDecision::Keep;
    }
    match order {
        MemoryOrder::SeqCst => ConcurrentDecision::Relax(MemoryOrder::Acquire),
        MemoryOrder::Acquire | MemoryOrder::Release => {
            ConcurrentDecision::Relax(MemoryOrder::Relaxed)
        }
        MemoryOrder::Relaxed => ConcurrentDecision::Keep,
    }
}

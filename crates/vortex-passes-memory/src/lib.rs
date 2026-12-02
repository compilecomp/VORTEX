// CEP:FILE crates/vortex-passes-memory/src/lib.rs
// CEP:WHAT Crate root for the memory/alias/speculation pass family: the
//        alias-analysis subsystem (catalogue items 171-174), the region
//        substrate that produces the CAMT fact shape (design 6.3, 6.6,
//        6.8), the GC and concurrency pass family (161-170, 216, 219-228),
//        the memory optimization family (175-184, 195-202, 206-208), and
//        the JIT speculation and vectorization family (185-194, 203-205,
//        209-215, 217-218).
// CEP:WHY Part II requires every catalogue item to exist as a real, tested
//        pass with an owning module; this crate is the owner of the memory
//        family and the producer of the alias facts that CAMT consumes.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE See per-module docs; every analysis is total and degrades to
//        conservative facts instead of failing.
// CEP:ASSUMES Input graphs satisfy Valid_IR; programs given to the solvers
//        are type-safe (the equality-based solver is sound for typed code).
// CEP:COST Library crate; per-level costs follow design 6.10.
// CEP:EVIDENCE cargo test -p vortex-passes-memory
//! VORTEX memory, alias, and speculation passes (catalogue items 161-228).
//!
//! [`alias`] is the points-to and Mod/Ref authority (design 6.4, 6.7):
//! Steensgaard unification at L0, bounded-round field- and
//! context-sensitive Andersen at L2, flow-sensitive refinement (172), and
//! Mod/Ref summaries (174). [`regions`] is the region-class substrate:
//! partition construction with escape projection, the whole-function Graph
//! Assign, and the publishing hook that emits the fact shape
//! `vortex-camt` consumes. [`gc_opt`] continues the GC family (161-170)
//! and the concurrency and memory-model family (216, 219-228). [`mem_opt`]
//! holds the memory-object optimizations (175-184, 195-202, 206-208).
//! [`jit_spec`] holds the speculation, tracing, and vectorization-legality
//! family (185-194, 203-205, 209-215, 217-218).

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod alias;
pub mod gc_opt;
pub mod jit_spec;
pub mod mem_opt;
pub mod regions;

pub use alias::{
    andersen_may_alias, context_sensitive_summaries, flow_sensitive, modref_summaries,
    solve_andersen, solve_steensgaard, steensgaard_may_alias, CallSite, Cell, CgNode,
    Constraint, ContextKey, FlowFacts, FlowOp, LocId, ModRefSummary, PointsToProgram, PtFacts,
    ANDERSEN_ROUNDS, CONTEXT_DEPTH, FORMAL_BASE,
};
pub use gc_opt::{
    card_table_opt, coalesce_dirty_cards, concurrency_pass, cycle_collection_roots,
    decompress_oop, compress_oop, generational_tuning, heap_bitmap_ops, lower_bump_alloc,
    lower_tm_block, partial_compression_ok, region_lowering, slab_free_list_choice,
    write_barrier_elimination, AllocPoolKind, BarrierDecision, BitmapOp, CardAction, CardSite,
    ConcurrentDecision, ConcurrentKind, ConcurrentSite, GcGeneration, MemoryOrder, NurseryPlan,
    NurseryStats, RefNode, RegionAllocSite, RegionLowering, TlabPlan, TlabState, TmBlock,
    TmDecision, WriteBarrierSite, CARD_BYTES, HTM_CAPACITY_BYTES, LINE_BYTES,
    LOCK_ELISION_MAX_CONTENTION, MARK_BITMAP_WORD_BITS, REF_CYCLE_THRESHOLD,
};
pub use jit_spec::{
    dependence_direction, guarded_devirtualization, hidden_class_plan, ic_state, ic_update,
    loop_vectorization_legality, megamorphic_split, method_handle_plan, multi_version_plan,
    parallel_legality_plan, profile_types, simd_intrinsic_lowering, slp_pack_plan,
    specialize_types, speculative_inline, trace_plan, Direction, HandleKind, IcKind,
    ParallelDecision, ShapeAction, ShapeEdge, SimdForm, SimdTarget, SpecDecision, VecLegality,
    VersionPlan, MEGA_THRESHOLD, POLY_THRESHOLD, SPEC_FREQ_THRESHOLD, TRACE_HOT_THRESHOLD,
};
pub use mem_opt::{
    allocation_eliminable, dictionary_lookup_plan, eliminate_allocation, field_hoistable,
    infer_alignment, lower_zero_cost_abstraction, memory_coalescing, non_temporal_eligible,
    object_inlining_plan, primitive_specialize, speculative_class_check, stack_slot_coloring,
    store_to_load_forwarding, unboxing_plan, write_combining_plan, ColorPlan, CoalesceDecision,
    CoalesceSite, FieldAccess, LookupOutcome, NtDecision, NtStore, SpecCheckDecision,
    StackSlot, NT_MIN_BYTES, SLOT_REUSE_MIN_BYTES, SPEC_CLASS_MIN_FREQ,
};
pub use regions::{
    assign_graph, assign_program, escape_facts_for_graph, publish_camt_facts, AllocEscape,
    EscapeFacts, GraphAliasFacts, Level, ProgramSite, RegionFacts, SiteKind, MAX_REGIONS,
};

// CEP:FILE crates/vortex-camt/src/lib.rs
// CEP:WHAT Crate root for the Cache-Aware Memory Transformation subsystem:
//        the Memory Hierarchy Extension tables, the vector memory-op shape
//        algebra, Gather/Scatter Coalescing (GSC), Stride-Predicted
//        Software Prefetch (SPP), and Data-Structure Layout Optimization
//        (DSLO) (design 6.2 through 6.5).
// CEP:WHY CAMT joins alias-analysis facts, profile data, and the memory
//        hierarchy cost model into cache-efficient memory access; every
//        transformation carries a machine-checkable legality certificate
//        and degrades instead of failing compilation.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE See per-module docs; every refusal is a typed outcome
//        (GscRejectReason, SppSkipReason, SoaRefusal) that keeps the
//        original access pattern or layout.
// CEP:ASSUMES Valid_IR input, current alias facts, lane bounds proofs
//        from the catalogue-100 machinery, and stride profiles from
//        T0/T1 when SPP is enabled; profiles inform SPP only (GSC
//        legality is static-stride-only, design 6.3).
// CEP:COST Shape O(1) per vector memory op; GSC decision O(1) per shape
//        after table lookup; SPP O(ops) per loop; DSLO O(F^2) per struct;
//        tier budget compliance is design 6.6 invariant 7.
// CEP:EVIDENCE cargo test -p vortex-camt
//! VORTEX CAMT: cache-aware memory transformation.
//!
//! Three cooperating transformations over the design 6.2 Memory Hierarchy
//! Extension: Gather/Scatter Coalescing (design 6.3) legalizes scattered
//! vector accesses into wide or deinterleaved contiguous accesses under
//! bounds proofs, region classes, strides, and alignment proofs;
//! Stride-Predicted Software Prefetch (design 6.4) inserts prefetches
//! under the five insertion conditions and withdraws them dynamically
//! through the requalification guard; Data-Structure Layout Optimization
//! (design 6.5) reorders, splits, and clusters structure fields with
//! statically decidable layout-pinning rules. The validity invariants of
//! design 6.6 are discharged by the tests in `tests/camt.rs`.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod dslo;
pub mod gsc;
pub mod hierarchy;
pub mod shape;
pub mod spp;

pub use dslo::{
    access_guard_required, affinity_weights, apply_layout_transformation, false_sharing_plan,
    layout_pinned, pack_lines, soa_plan, split_hot_cold, CoAccessFacts, Decided, DescriptorLayout,
    FalseSharingPlan, FieldSpec, HotColdPlan, LineCluster, PackedField, PackedLayout, PlaneSpec,
    SoaPlan, SoaRefusal, TypeFacts, INITIAL_LAYOUT_VERSION, SOA_LEDGER_ASSUMPTION,
};
pub use gsc::{
    coalesce, coalesce_affine, coalesce_indexed, scatter_ordering_legality, widening_legality,
    BoundsProof, FaultSuppress, GscRecipe, GscRejectReason, OrderingLegality, WideningDecision,
    WideningRefusal, WideningRequest, RECOVERY_SPILL_SLOTS,
};
pub use hierarchy::{
    reference_avx512_class, wide_load_cost_cycles, BandwidthModel, CacheGeometry, CoverageRule,
    GatherScatterUnit, GcActivitySignal, LineGeometry, MemoryHierarchy, PrefetchClass,
    PrefetchVariant, PrefetcherCoverage,
};
pub use shape::{
    extract_shape, is_reference_like, scalar_size, AffineShape, AliasFacts, IndexForm, IndexSource,
    IndexedShape, MaskClass, MemorySurface, RejectReason, Shape, VectorMemOp,
};
pub use spp::{
    coverage_class, distance_plan, plan_prefetches, prefetch_distance, requalification_step,
    stride_is_stable, DistancePlan, LoopContext, PrefetchFamily, PrefetchSite,
    RequalificationAction, RequalificationGuard, SppPlan, SppSkipReason, StrideBucket,
    StrideHistogram, MAX_DISTANCE_LANES, STABILITY_THRESHOLD,
};

/// Policy toggles for one CAMT run (design 6.1): which of the three
/// transformations may fire, and which target facts are present. A
/// disabled transformation leaves its inputs untouched (design 6.2
/// failure behavior: CAMT degrades, never fails compilation).
// CEP:WHAT Holds the per-run transformation toggles and feature flags.
// CEP:WHY Design 6.1 gates the transformations on target facts; policy
//        lives in one type so callers cannot half-configure a run.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-camt
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CamtConfig {
    /// Enable Gather/Scatter Coalescing (design 6.3).
    pub gsc_enabled: bool,
    /// Enable Stride-Predicted Software Prefetch (design 6.4); requires
    /// profiles to have any effect.
    pub spp_enabled: bool,
    /// Enable Data-Structure Layout Optimization (design 6.5); static-only
    /// mode without the profile extensions.
    pub dslo_enabled: bool,
    /// The target's wide/gather forms suppress faults (AVX-512-class,
    /// design 6.3 optional variants).
    pub fault_suppress_supported: bool,
    /// The owned T0/T1 DSLO profile extensions (field co-access counters,
    /// writer-thread capture, design 6.5) are available.
    pub dslo_profile_extensions: bool,
}

impl Default for CamtConfig {
    /// All transformations enabled, fault suppression off, DSLO profile
    /// extensions absent: the conservative static-only default.
    fn default() -> Self {
        CamtConfig {
            gsc_enabled: true,
            spp_enabled: true,
            dslo_enabled: true,
            fault_suppress_supported: false,
            dslo_profile_extensions: false,
        }
    }
}

/// Counters produced by one CAMT run over a loop's vector memory ops
/// (design 6.7 cost accounting): what coalesced, what was refused, what
/// prefetch was inserted, and which refusals fired. DSLO is type-level
/// and driven per type descriptor, so its effects are counted by the
/// caller through [`dslo::apply_layout_transformation`].
// CEP:WHAT Reports the per-run transformation counters.
// CEP:WHY Tests, budgets, and the pipeline verifier read the counters.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-camt
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CamtStats {
    /// Vector memory ops the GSC pass considered.
    pub ops_considered: usize,
    /// Ops that received a coalescing recipe other than `Unchanged`.
    pub ops_coalesced: usize,
    /// Ops left unchanged, each with a documented refusal reason.
    pub ops_unchanged: usize,
    /// Prefetch families inserted for the loop.
    pub prefetch_families: usize,
    /// Ops prefetch insertion was disabled for, each with a documented
    /// skip reason.
    pub prefetch_skips: usize,
    /// True when any op was coalesced or any family inserted.
    pub any_transformation: bool,
}

/// One CAMT run over a loop: coalesces the vector memory ops in order,
/// plans the prefetch families for the loop, and returns the per-op
/// recipes, the prefetch plan, and the aggregate counters. Ops run GSC
/// first and independently of SPP: a profile/stride mismatch can never
/// produce wrong lanes because GSC legality is static-stride-only
/// (design 6.3, red-team note 2).
// CEP:WHAT Runs GSC and SPP over one loop and aggregates the counters.
// CEP:WHY Callers need the documented one-entry pipeline; the recipe and
//        plan vectors keep input order for the verifier.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; every refusal is a typed per-op outcome and
//        the compilation degrades instead of failing (design 6.2).
// CEP:ASSUMES proofs and footprints are parallel to ops; a missing entry
//        means no bounds proof and no reordered-across footprint.
// CEP:COST O(ops) GSC decisions plus O(ops * families) SPP dedup scan.
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a23
pub fn run_camt(
    ops: &[VectorMemOp],
    proofs: &[Option<BoundsProof>],
    reordered_across_footprints: &[u64],
    alias: &AliasFacts,
    hierarchy: &MemoryHierarchy,
    sites: &[PrefetchSite<'_>],
    loop_ctx: &LoopContext,
    gc_signal: GcActivitySignal,
    config: CamtConfig,
) -> (Vec<GscRecipe>, SppPlan, CamtStats) {
    let fs = FaultSuppress {
        supported: config.fault_suppress_supported,
    };
    let mut recipes = Vec::with_capacity(ops.len());
    let mut stats = CamtStats {
        ops_considered: ops.len(),
        ..CamtStats::default()
    };
    for (i, op) in ops.iter().enumerate() {
        let recipe = if config.gsc_enabled {
            let proof = proofs.get(i).and_then(|p| p.as_ref());
            let footprint = reordered_across_footprints.get(i).copied().unwrap_or(0);
            coalesce(op, proof, footprint, alias, hierarchy, &fs)
        } else {
            GscRecipe::Unchanged(GscRejectReason::PassDisabled)
        };
        if matches!(recipe, GscRecipe::Unchanged(_)) {
            stats.ops_unchanged += 1;
        } else {
            stats.ops_coalesced += 1;
        }
        recipes.push(recipe);
    }
    let spp = if config.spp_enabled {
        plan_prefetches(sites, loop_ctx, alias, hierarchy, gc_signal)
    } else {
        SppPlan::default()
    };
    stats.prefetch_families = spp.families.len();
    stats.prefetch_skips = spp.skipped.len();
    stats.any_transformation = stats.ops_coalesced > 0 || stats.prefetch_families > 0;
    (recipes, spp, stats)
}

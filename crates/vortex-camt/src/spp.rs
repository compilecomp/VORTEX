// CEP:FILE crates/vortex-camt/src/spp.rs
// CEP:WHAT Stride-Predicted Software Prefetch (design 6.4): the stride
//        stability test, prefetch distance derived from the modulo
//        schedule with trip-count bucket versioning, the five insertion
//        conditions, variant selection, and the requalification guard.
// CEP:WHY design.md 6.4: software prefetch is a pure hint, so insertion is
//        decided by the conjunction of profile stability, trip-count
//        feasibility, hardware-coverage, deduplication, and the bandwidth
//        budget; any failure disables insertion for that op only.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every refusal returns a documented SppSkipReason; the plan
//        drops families and keeps the loop, never guesses a distance.
// CEP:ASSUMES Histograms come from T0/T1 profiling (profiles inform SPP
//        only; GSC legality is static-stride-only by design 6.3); the
//        modulo-schedule prologue is resource-correct by construction.
// CEP:COST O(ops) analysis per loop; O(1) emission per family; one
//        compare per trip-count-versioned family; one guard counter per
//        family.
// CEP:EVIDENCE cargo test -p vortex-camt
//! Stride-Predicted Software Prefetch (design 6.4).
//!
//! Profiles inform SPP only: a profile and static-stride mismatch can
//! never produce wrong lanes because GSC legality (design 6.3) is
//! static-stride-only. The prefetch distance is the prologue length of
//! the actual modulo schedule, not a latency-over-II guess; loops that
//! are not modulo-scheduled take the distance from the latency tables
//! with the scheduler's nominal initiation interval. Trip-count-sensitive
//! cases compile two distance variants selected by one trip-count
//! compare.

use crate::hierarchy::{
    CacheGeometry, GcActivitySignal, MemoryHierarchy, PrefetchClass, PrefetchVariant,
};
use crate::shape::AliasFacts;

/// Stability threshold for the dominant stride probability (design 6.4:
/// a stride is stable when P(sigma_dom) >= 0.9).
pub const STABILITY_THRESHOLD: f64 = 0.9;

/// Upper bound on the inserted prefetch distance in lanes; bounds the
/// two-bucket compare and the prologue on degenerate model inputs.
pub const MAX_DISTANCE_LANES: u32 = 1024;

/// One bucket of a per-op stride histogram (design 6.4 profile input).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StrideBucket {
    /// The stride value in bytes.
    pub stride: i64,
    /// Observation count recorded by T0/T1 profiling.
    pub observations: u64,
}

/// Bucketed stride histogram for one profiled memory op.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StrideHistogram {
    /// Buckets in declaration order; ties resolve to the earliest bucket.
    pub buckets: Vec<StrideBucket>,
}

impl StrideHistogram {
    /// Total observations across all buckets.
    // CEP:WHAT Sums the histogram observation counts.
    // CEP:WHY The stability test normalizes by the total.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(buckets).
    // CEP:EVIDENCE cargo test -p vortex-camt
    #[must_use]
    pub fn total(&self) -> u64 {
        self.buckets.iter().map(|b| b.observations).sum()
    }

    /// The dominant stride and its probability P(sigma_dom); `None` for an
    /// empty histogram. Ties resolve to the earliest declared bucket, so
    /// the result is deterministic.
    // CEP:WHAT Finds the dominant stride bucket and its probability.
    // CEP:WHY Design 6.4 defines stability over the dominant stride.
    // CEP:STATUS complete
    // CEP:FAILURE Returns None for an empty histogram.
    // CEP:ASSUMES None.
    // CEP:COST O(buckets).
    // CEP:EVIDENCE cargo test -p vortex-camt
    #[must_use]
    pub fn dominant(&self) -> Option<(i64, f64)> {
        let total = self.total();
        if total == 0 {
            return None;
        }
        let mut best: Option<&StrideBucket> = None;
        for b in &self.buckets {
            if best.map_or(true, |w| b.observations > w.observations) {
                best = Some(b);
            }
        }
        let w = best?;
        Some((w.stride, w.observations as f64 / total as f64))
    }
}

/// The stride stability test (design 6.4): a stride is stable when
/// P(sigma_dom) >= 0.9 and consistent with the static IV analysis where
/// one is available. A profile alone (pointer chasing with profiled
/// offsets) may also establish stability. Returns the stable stride,
/// or `None` when the profile is absent, unstable, or inconsistent.
// CEP:WHAT Implements the P >= 0.9 stability test with static consistency.
// CEP:WHY Design 6.4 gates every insertion on the profile input; a
//        profile/static mismatch must not insert.
// CEP:STATUS complete
// CEP:FAILURE Returns None for absent, unstable, or inconsistent input.
// CEP:ASSUMES static_stride carries the IV-analysis slope when known.
// CEP:COST O(buckets).
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a11
#[must_use]
pub fn stride_is_stable(
    profile: Option<&StrideHistogram>,
    static_stride: Option<i64>,
) -> Option<i64> {
    let h = profile?;
    let (dominant, p) = h.dominant()?;
    if p < STABILITY_THRESHOLD {
        return None;
    }
    if let Some(s) = static_stride {
        if s != dominant {
            return None;
        }
    }
    Some(dominant)
}

/// Loop facts consumed by SPP (design 6.4 domain): schedule, trip count,
/// versioning, and the in-loop store surfaces.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoopContext {
    /// True when the loop is modulo-scheduled (catalogue opt. 93/95).
    pub modulo_scheduled: bool,
    /// Prologue length of the actual modulo schedule, in lanes.
    pub prologue_length_lanes: u32,
    /// Scheduler's nominal initiation interval in cycles.
    pub nominal_ii_cycles: u64,
    /// Whether the loop is predicated (catalogue opt. 104/105 route of
    /// the trip-count condition).
    pub predicated: bool,
    /// Proven trip-count lower bound.
    pub trip_count_min: u64,
    /// Proven trip-count upper bound.
    pub trip_count_max: u64,
    /// Whether the vectorization skeleton can supply a versioning check.
    pub versioning_available: bool,
    /// Region classes stored inside the loop.
    pub store_regions: Vec<u32>,
    /// Region classes carrying non-temporal stores in the loop.
    pub nt_store_regions: Vec<u32>,
}

/// The prefetch distance (design 6.4): the prologue length of the actual
/// modulo schedule; for loops that are not modulo-scheduled, the latency
/// tables (the worst modeled miss latency, L3) over the nominal
/// initiation interval. Clamped to [`MAX_DISTANCE_LANES`].
// CEP:WHAT Derives the prefetch distance from schedule or latency tables.
// CEP:WHY Design red-team note 5 bans the latency-over-II guess where a
//        resource-correct schedule exists.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; degenerate inputs clamp to the bounds.
// CEP:ASSUMES One iteration consumes one element per profiled stream.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a12
#[must_use]
pub fn prefetch_distance(loop_ctx: &LoopContext, cache: &CacheGeometry) -> u32 {
    if loop_ctx.modulo_scheduled {
        return loop_ctx.prologue_length_lanes.min(MAX_DISTANCE_LANES);
    }
    let latency = u64::from(cache.l3_latency_cycles);
    let ii = loop_ctx.nominal_ii_cycles.max(1);
    let d = (latency + ii - 1) / ii;
    d.clamp(1, u64::from(MAX_DISTANCE_LANES)) as u32
}

/// Distance plan for one prefetch family: the distance, and the
/// trip-count bucket versioning that selects between two distance
/// variants with one compare (design 6.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DistancePlan {
    /// Distance for the long bucket (or the single variant).
    pub distance_lanes: u32,
    /// True when two distance variants are compiled behind one
    /// trip-count compare.
    pub trip_count_versioned: bool,
    /// Distance for the short bucket; zero when not versioned.
    pub short_bucket_lanes: u32,
    /// The trip-count threshold of the single versioning compare.
    pub compare_threshold: u64,
}

/// Trip-count feasibility with bucket versioning (design 6.4 condition
/// 2): trip count >= d + 2 by IV proof, or the loop predicated or
/// versioned accordingly. `None` when no route applies.
// CEP:WHAT Builds the single or two-bucket distance plan.
// CEP:WHY A loop whose trip count varies by orders of magnitude needs a
//        sane distance either way (design 6.4).
// CEP:STATUS complete
// CEP:FAILURE Returns None when the trip count is infeasible without a
//        predication or versioning route.
// CEP:ASSUMES trip_count_min/max are IV-proven bounds.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a13
#[must_use]
pub fn distance_plan(loop_ctx: &LoopContext, cache: &CacheGeometry) -> Option<DistancePlan> {
    let d = prefetch_distance(loop_ctx, cache);
    let threshold = u64::from(d) + 2;
    if loop_ctx.trip_count_min >= threshold || loop_ctx.predicated {
        return Some(DistancePlan {
            distance_lanes: d,
            trip_count_versioned: false,
            short_bucket_lanes: 0,
            compare_threshold: threshold,
        });
    }
    if loop_ctx.versioning_available && loop_ctx.trip_count_max >= threshold {
        // Two distance variants behind one compare; the short bucket runs
        // a quarter-length distance.
        let short = (d / 4).max(1);
        return Some(DistancePlan {
            distance_lanes: d,
            trip_count_versioned: true,
            short_bucket_lanes: short,
            compare_threshold: threshold,
        });
    }
    None
}

/// One candidate prefetch site: a profiled vector load and its memory
/// facts (design 6.4 domain).
#[derive(Debug, Clone)]
pub struct PrefetchSite<'a> {
    /// Identity of the profiled op.
    pub op_id: u32,
    /// Region class of the load.
    pub region: u32,
    /// Static IV-analysis stride in bytes; `None` for pointer chasing.
    pub static_stride: Option<i64>,
    /// Stride histogram from T0/T1 profiling.
    pub profile: Option<&'a StrideHistogram>,
    /// Estimated working set in bytes.
    pub working_set_bytes: u64,
    /// Estimated reuse distance in bytes.
    pub reuse_distance_bytes: u64,
    /// Address offset of the access within one iteration, relative to
    /// the region base; input to the deduplication window.
    pub offset_in_iteration_bytes: u64,
    /// Element size in bytes.
    pub elem_size: u32,
    /// Whether the site is a streaming tail candidate.
    pub is_streaming_tail: bool,
}

/// Why insertion was disabled for one op (design 6.4 conditions).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SppSkipReason {
    /// No stride histogram: profiles are absent, so SPP is disabled.
    NoProfile,
    /// P(sigma_dom) < 0.9, or the profile contradicts the static stride.
    UnstableStride,
    /// A splat stream advances no lines; per-iteration insertion is
    /// refused.
    ZeroStride,
    /// A store in the loop may-alias the prefetch region; the prefetched
    /// bandwidth would be wasted (condition 1).
    RegionDiscipline,
    /// No trip-count route satisfies d + 2 (condition 2).
    TripCountInfeasible,
    /// The hardware prefetcher already covers the pattern (condition 3).
    HardwareCovered,
    /// Another prefetch for the same region lies within d*sigma lanes
    /// (condition 4).
    DuplicateWithinDistance,
    /// The streaming tail overlaps non-temporal stores on the same lines.
    NtStoreDoubleHint,
    /// The bandwidth headroom is spent (condition 5); the family is
    /// disabled, the compilation is not.
    BudgetExhausted,
    /// A needed Memory Hierarchy table entry is missing (design 6.2).
    MissingHierarchyEntry,
}

/// One inserted prefetch family (design 6.4): distance, versioning, and
/// the variant, with the stride the requalification guard guards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrefetchFamily {
    /// Identity of the profiled op.
    pub op_id: u32,
    /// Region class of the prefetch stream.
    pub region: u32,
    /// The stable stride the family is compiled against.
    pub guarded_stride: i64,
    /// Prefetch distance in lanes.
    pub distance_lanes: u32,
    /// Whether two distance variants sit behind one trip-count compare.
    pub trip_count_versioned: bool,
    /// Short-bucket distance; zero when not versioned.
    pub short_bucket_lanes: u32,
    /// The trip-count threshold of the versioning compare.
    pub compare_threshold: u64,
    /// Selected prefetch variant (design 6.4 variant selection).
    pub variant: PrefetchVariant,
    /// Predicted steady-state traffic in bytes per iteration.
    pub predicted_traffic_bytes_per_iteration: u64,
    /// Address offset within one iteration; dedup bookkeeping.
    pub offset_in_iteration_bytes: u64,
}

/// The SPP plan for one loop: inserted families and per-op skips.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SppPlan {
    /// Inserted prefetch families, in site order.
    pub families: Vec<PrefetchFamily>,
    /// Ops insertion was disabled for, with the documented reason.
    pub skipped: Vec<(u32, SppSkipReason)>,
}

impl SppPlan {
    /// Whether no family was inserted and nothing was skipped.
    // CEP:WHAT Reports emptiness of the plan.
    // CEP:WHY Callers detect the fully-degraded loop cheaply.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-camt
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.families.is_empty() && self.skipped.is_empty()
    }
}

/// The hardware-prefetcher pattern class of a stable stream (design 6.2
/// coverage table input).
// CEP:WHAT Classifies a stream into a prefetcher pattern class.
// CEP:WHY Condition 3 consults the coverage table per class.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES static_stride is None exactly for pointer chasing.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-camt
#[must_use]
pub fn coverage_class(
    static_stride: Option<i64>,
    stable_stride: i64,
    elem_size: u32,
) -> PrefetchClass {
    match static_stride {
        None => PrefetchClass::PointerChase,
        Some(_) if stable_stride == i64::from(elem_size) => PrefetchClass::UnitStride,
        Some(_) => PrefetchClass::ConstStride,
    }
}

/// Insertion decision for one loop (design 6.4): every condition must
/// hold; any failure disables insertion for that op only. Conditions in
/// evaluation order: profile stability, (1) region discipline, (3)
/// hardware coverage, variant-selection non-double-hinting, (2)
/// trip-count feasibility, (4) deduplication within d*sigma, (5) the
/// bandwidth budget with the GC-activity guard applied by the
/// bandwidth model.
// CEP:WHAT Plans the prefetch families of one loop under conditions 1-5.
// CEP:WHY Design 6.4: prefetch is pure, so every gate protects bandwidth,
//        never correctness; overruns disable families, not the loop.
// CEP:STATUS complete
// CEP:FAILURE Returns skips with documented reasons; never panics.
// CEP:ASSUMES sites are the loop's profiled loads; alias facts are
//        current; gc_signal comes from the collection policy.
// CEP:COST O(ops * families) dedup scan, O(ops) otherwise.
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a14
pub fn plan_prefetches(
    sites: &[PrefetchSite<'_>],
    loop_ctx: &LoopContext,
    alias: &AliasFacts,
    hierarchy: &MemoryHierarchy,
    gc_signal: GcActivitySignal,
) -> SppPlan {
    let mut families: Vec<PrefetchFamily> = Vec::new();
    let mut skipped: Vec<(u32, SppSkipReason)> = Vec::new();
    let Some(bandwidth) = hierarchy.bandwidth else {
        for s in sites {
            skipped.push((s.op_id, SppSkipReason::MissingHierarchyEntry));
        }
        return SppPlan { families, skipped };
    };
    let Some(cache) = hierarchy.cache else {
        for s in sites {
            skipped.push((s.op_id, SppSkipReason::MissingHierarchyEntry));
        }
        return SppPlan { families, skipped };
    };
    let Some(prefetcher) = hierarchy.prefetcher.as_ref() else {
        for s in sites {
            skipped.push((s.op_id, SppSkipReason::MissingHierarchyEntry));
        }
        return SppPlan { families, skipped };
    };
    // Condition 5 setup: the per-iteration headroom over the trip-count
    // bucket; the GC-activity guard halves it while evacuation is active,
    // and runs unguarded without the signal (design 6.4).
    let ii = loop_ctx.nominal_ii_cycles.max(1);
    let Some(mut remaining) = bandwidth.iteration_headroom_bytes(ii, gc_signal) else {
        for s in sites {
            skipped.push((s.op_id, SppSkipReason::MissingHierarchyEntry));
        }
        return SppPlan { families, skipped };
    };
    for site in sites {
        let Some(profile) = site.profile else {
            skipped.push((site.op_id, SppSkipReason::NoProfile));
            continue;
        };
        let Some(stride) = stride_is_stable(Some(profile), site.static_stride) else {
            skipped.push((site.op_id, SppSkipReason::UnstableStride));
            continue;
        };
        if stride == 0 {
            skipped.push((site.op_id, SppSkipReason::ZeroStride));
            continue;
        }
        // Condition 1: prefetch is read-only, so a store may-aliasing the
        // window wastes bandwidth only; refuse conservatively.
        if loop_ctx
            .store_regions
            .iter()
            .any(|r| alias.may_alias(*r, site.region))
        {
            skipped.push((site.op_id, SppSkipReason::RegionDiscipline));
            continue;
        }
        // Condition 3: refuse to duplicate hardware behavior; a range no
        // rule speaks about disables insertion (design 6.2 failure path).
        let class = coverage_class(site.static_stride, stride, site.elem_size);
        match prefetcher.covers(class, site.working_set_bytes) {
            None => {
                skipped.push((site.op_id, SppSkipReason::MissingHierarchyEntry));
                continue;
            }
            Some(true) => {
                skipped.push((site.op_id, SppSkipReason::HardwareCovered));
                continue;
            }
            Some(false) => {
                // Coverage too low: intentionally no prefetch site.
            }
        }
        // Variant selection: streaming tails never double-hint lines that
        // non-temporal stores in the same loop already cover.
        if site.is_streaming_tail && loop_ctx.nt_store_regions.contains(&site.region) {
            skipped.push((site.op_id, SppSkipReason::NtStoreDoubleHint));
            continue;
        }
        // Condition 2: trip-count feasibility, single or versioned.
        let Some(distance) = distance_plan(loop_ctx, &cache) else {
            skipped.push((site.op_id, SppSkipReason::TripCountInfeasible));
            continue;
        };
        // Condition 4: no other prefetch for the same region within
        // d*sigma lanes of this site's offset.
        let window = u64::from(distance.distance_lanes) * stride.unsigned_abs();
        let duplicate = families.iter().any(|f| {
            f.region == site.region
                && f.offset_in_iteration_bytes
                    .abs_diff(site.offset_in_iteration_bytes)
                    < window
        });
        if duplicate {
            skipped.push((site.op_id, SppSkipReason::DuplicateWithinDistance));
            continue;
        }
        let Some(variant) = hierarchy.variant_for_reuse_distance(site.reuse_distance_bytes) else {
            skipped.push((site.op_id, SppSkipReason::MissingHierarchyEntry));
            continue;
        };
        // Condition 5: steady-state traffic is the stride bytes per
        // iteration (one new line every ceil(line/stride) iterations),
        // clamped to the line granularity. Overruns disable the family.
        let traffic = stride
            .unsigned_abs()
            .clamp(1, u64::from(cache.line_size_bytes));
        if traffic > remaining {
            skipped.push((site.op_id, SppSkipReason::BudgetExhausted));
            continue;
        }
        remaining -= traffic;
        families.push(PrefetchFamily {
            op_id: site.op_id,
            region: site.region,
            guarded_stride: stride,
            distance_lanes: distance.distance_lanes,
            trip_count_versioned: distance.trip_count_versioned,
            short_bucket_lanes: distance.short_bucket_lanes,
            compare_threshold: distance.compare_threshold,
            variant,
            predicted_traffic_bytes_per_iteration: traffic,
            offset_in_iteration_bytes: site.offset_in_iteration_bytes,
        });
    }
    SppPlan { families, skipped }
}

/// Outcome of one requalification step (design 6.4 dynamic requalification).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequalificationAction {
    /// The profile still proves the guarded stride; the family stays.
    Keep,
    /// The stride change tripped the guard: raise a deopt event and let
    /// the requeued compilation drop the prefetch for that op.
    DeoptAndDropPrefetch,
}

/// The per-family stride-guard counter (design 6.4, speculation hygiene
/// mirroring the T1 validity invariant 8 discipline).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequalificationGuard {
    /// The stable stride the family was compiled against.
    pub guarded_stride: i64,
    /// Whether the family is currently inserted.
    pub active: bool,
    /// The guard trip counter.
    pub trips: u64,
}

impl Default for RequalificationGuard {
    /// A guard over stride 0 is inactive by construction; families are
    /// always created with their stable stride.
    fn default() -> Self {
        Self {
            guarded_stride: 0,
            active: false,
            trips: 0,
        }
    }
}

/// One dynamic requalification step (design 6.4): when the profile still
/// proves the guarded stride the family stays; a disproved or changed
/// stride trips the guard once, deactivates the family, and routes it to
/// the deopt event whose requeued compilation drops the prefetch.
// CEP:WHAT Implements the stride-guard counter transition.
// CEP:WHY Design 6.4 bounds the downside of profile staleness.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the guard state is monotone in trips.
// CEP:ASSUMES profile is the current T0/T1 histogram for the op.
// CEP:COST O(buckets).
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a15
pub fn requalification_step(
    guard: &mut RequalificationGuard,
    profile: Option<&StrideHistogram>,
    static_stride: Option<i64>,
) -> RequalificationAction {
    match stride_is_stable(profile, static_stride) {
        Some(s) if s == guard.guarded_stride => {
            guard.active = true;
            RequalificationAction::Keep
        }
        _ => {
            guard.trips += 1;
            guard.active = false;
            RequalificationAction::DeoptAndDropPrefetch
        }
    }
}

// CEP:FILE crates/vortex-camt/src/hierarchy.rs
// CEP:WHAT The Memory Hierarchy Extension (design 6.2): cache geometry,
//        gather/scatter unit, hardware-prefetcher coverage, bandwidth
//        headroom, and line geometry tables with access-cost functions.
// CEP:WHY design.md 6.2 states the TMD disclaims memory-hierarchy modeling,
//        so CAMT owns these tables; a missing table entry disables the
//        corresponding transformation instead of guessing a cost.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every lookup returns Option or a documented refusal; missing
//        entries degrade the transformation set, never the compilation.
// CEP:ASSUMES Per-core, per-cycle figures for one feature set; the
//        reference feature sets are model inputs, not measured claims.
// CEP:COST O(1) per cost lookup; O(rules) per coverage query.
// CEP:EVIDENCE cargo test -p vortex-camt
//! Memory Hierarchy Extension tables and cost functions (design 6.2).
//!
//! The tables are the owned TMD extension of design 6.2. Until a target
//! supplies a table, the transformations that need it are disabled on that
//! target: every accessor returns an [`Option`] and callers treat `None`
//! as "transformation disabled" (design 6.2 failure behavior).

/// Cache geometry: line size and per-level sizes and latencies (design 6.2).
#[derive(Debug, Clone, Copy)]
pub struct CacheGeometry {
    /// Cache line size in bytes.
    pub line_size_bytes: u32,
    /// L1 capacity in bytes.
    pub l1_bytes: u32,
    /// L1 load-to-use latency in cycles.
    pub l1_latency_cycles: u32,
    /// L2 capacity in bytes.
    pub l2_bytes: u32,
    /// L2 latency in cycles.
    pub l2_latency_cycles: u32,
    /// L3 capacity in bytes.
    pub l3_bytes: u32,
    /// L3 latency in cycles.
    pub l3_latency_cycles: u32,
    /// TLB reach in bytes.
    pub tlb_reach_bytes: u32,
}

/// Gather/scatter unit table (design 6.2): throughput, latency, port
/// sharing, per-element fallback cost, and the modeled compare-and-select
/// speedup when the target models that recipe.
#[derive(Debug, Clone, Copy)]
pub struct GatherScatterUnit {
    /// Sustained throughput in elements per cycle.
    pub throughput_elements_per_cycle: f64,
    /// Instruction latency in cycles.
    pub latency_cycles: u32,
    /// Port-sharing factor; 1.0 means a dedicated port, larger values
    /// scale the latency term.
    pub port_sharing_factor: f64,
    /// Cost of one scalarized element access in cycles.
    pub per_element_fallback_cost_cycles: u32,
    /// Modeled speedup of the vectorized compare-and-select recipe over the
    /// gather unit; `None` when the target does not model the recipe
    /// (design 6.3 recipe matrix: compare-and-select only where the TMD
    /// models it favorable).
    pub compare_select_speedup: Option<f64>,
}

impl GatherScatterUnit {
    /// Cost of retaining a gather/scatter of `elements` lanes, in cycles:
    /// throughput-limited issue plus one latency term scaled by port sharing.
    // CEP:WHAT Computes the retained gather/scatter cost from the unit table.
    // CEP:WHY Recipe selection (design 6.3) prices retention against the
    //        coalesced recipes with the same model, never heuristics.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; a non-positive throughput is clamped to a
    //        small positive value to keep the division defined.
    // CEP:ASSUMES elements is the vector length in lanes.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-camt
    // CEP:ID: CAMT-a01
    #[must_use]
    pub fn gather_cost_cycles(&self, elements: u32) -> u64 {
        let elements = f64::from(elements);
        let lambda = self.throughput_elements_per_cycle.max(0.001);
        let issue = (elements / lambda).ceil();
        let ports = self.port_sharing_factor.max(1.0);
        issue as u64 + (ports * f64::from(self.latency_cycles)) as u64
    }

    /// Cost of the scalarized fallback: one element at a time at the
    /// per-element fallback cost (design 6.2 gather/scatter table).
    // CEP:WHAT Computes the scalarized per-element fallback cost.
    // CEP:WHY The rejection rule keeps uncoalescable ops; their price is
    //        this linear fallback.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-camt
    #[must_use]
    pub fn scalar_fallback_cost_cycles(&self, elements: u32) -> u64 {
        u64::from(self.per_element_fallback_cost_cycles) * u64::from(elements)
    }

    /// Modeled cost of the compare-and-select recipe; `None` when the
    /// target does not model it.
    // CEP:WHAT Prices the compare-and-select recipe from the modeled speedup.
    // CEP:WHY Design 6.3 emits compare-and-select only where the TMD models
    //        it favorable over the gather unit.
    // CEP:STATUS complete
    // CEP:FAILURE Returns None for unmodeled targets; callers retain the
    //        gather form.
    // CEP:ASSUMES The speedup applies to the lane count of the access.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-camt
    #[must_use]
    pub fn compare_select_cost_cycles(&self, elements: u32) -> Option<u64> {
        let speedup = self.compare_select_speedup?;
        Some((self.gather_cost_cycles(elements) as f64 / speedup).ceil() as u64)
    }
}

/// Hardware-prefetcher pattern classes (design 6.2 coverage table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrefetchClass {
    /// Unit-stride sequential streaming.
    UnitStride,
    /// Constant stride up to the modeled stride bound.
    ConstStride,
    /// Pointer chasing; hardware prefetchers do not cover it.
    PointerChase,
}

/// One coverage rule: pattern class by working-set bound to covered y/n.
#[derive(Debug, Clone, Copy)]
pub struct CoverageRule {
    /// Pattern class the rule applies to.
    pub class: PrefetchClass,
    /// Largest working set in bytes the rule speaks about.
    pub max_working_set_bytes: u32,
    /// Whether the hardware prefetcher covers the pattern in this range.
    pub covered: bool,
}

/// Hardware-prefetcher coverage table (design 6.2).
#[derive(Debug, Clone)]
pub struct PrefetcherCoverage {
    /// Rules, consulted in declaration order.
    pub rules: Vec<CoverageRule>,
}

impl PrefetcherCoverage {
    /// The coverage verdict for a pattern class at a working-set size.
    /// `None` means no rule speaks about the range: the corresponding
    /// transformation is disabled (design 6.2 failure behavior).
    // CEP:WHAT Looks up the coverage verdict for a class and working set.
    // CEP:WHY SPP skips patterns the hardware already covers; an unmapped
    //        range must disable insertion, not assume coverage.
    // CEP:STATUS complete
    // CEP:FAILURE Returns None when no rule matches; callers disable SPP.
    // CEP:ASSUMES Rules are declared smallest-working-set first.
    // CEP:COST O(rules).
    // CEP:EVIDENCE cargo test -p vortex-camt
    #[must_use]
    pub fn covers(&self, class: PrefetchClass, working_set_bytes: u64) -> Option<bool> {
        self.rules
            .iter()
            .find(|r| {
                r.class == class && u64::from(r.max_working_set_bytes) >= working_set_bytes
            })
            .map(|r| r.covered)
    }
}

/// GC-evacuation activity signal consumed by the bandwidth budget
/// (design 6.4 condition 5; an owned GC extension input).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GcActivitySignal {
    /// The signal is available; `evacuation_active` reports the flag.
    Guarded {
        /// True while concurrent evacuation competes for bandwidth.
        evacuation_active: bool,
    },
    /// The signal is unavailable; the budget runs unguarded and the
    /// profile-guard path remains the fallback (design 6.4).
    Unavailable,
}

/// Bandwidth model (design 6.2): sustained bandwidth and the prefetch
/// headroom fraction (default 0.25 by design).
#[derive(Debug, Clone, Copy)]
pub struct BandwidthModel {
    /// Sustained bandwidth in bytes per cycle.
    pub sustained_bytes_per_cycle: f64,
    /// Prefetch headroom fraction of the sustained bandwidth.
    pub headroom_fraction: f64,
}

impl BandwidthModel {
    /// Prefetch bytes allowed per loop iteration at initiation interval
    /// `ii_cycles`. The GC-activity guard halves the budget while evacuation
    /// is active; without the signal the budget runs unguarded (design 6.4).
    /// `None` when the initiation interval is zero (degenerate input).
    // CEP:WHAT Computes the per-iteration prefetch byte budget.
    // CEP:WHY Budget compliance (design 6.6 invariant 7) needs a concrete
    //        per-iteration ceiling derived from the tables.
    // CEP:STATUS complete
    // CEP:FAILURE Returns None for a zero initiation interval.
    // CEP:ASSUMES One prefetch line per iteration per profiled op.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-camt
    // CEP:ID: CAMT-a02
    #[must_use]
    pub fn iteration_headroom_bytes(
        &self,
        ii_cycles: u64,
        signal: GcActivitySignal,
    ) -> Option<u64> {
        if ii_cycles == 0 {
            return None;
        }
        let fraction = match signal {
            GcActivitySignal::Guarded {
                evacuation_active: true,
            } => self.headroom_fraction / 2.0,
            _ => self.headroom_fraction,
        };
        let bytes = self.sustained_bytes_per_cycle * ii_cycles as f64 * fraction;
        Some(bytes.floor() as u64)
    }
}

/// Line and geometry constants (design 6.2): padding granularity and the
/// replication coherence threshold.
#[derive(Debug, Clone, Copy)]
pub struct LineGeometry {
    /// Padding granularity in bytes for false-sharing elimination.
    pub padding_granularity_bytes: u32,
    /// Per-thread replication stays below this coherence threshold.
    pub replication_coherence_threshold_threads: u32,
}

/// The Memory Hierarchy Extension instance for one target feature set.
/// Every table is optional; a missing table disables the transformations
/// that read it (design 6.2 failure behavior).
#[derive(Debug, Clone, Default)]
pub struct MemoryHierarchy {
    /// Cache geometry table.
    pub cache: Option<CacheGeometry>,
    /// Gather/scatter unit table.
    pub gs_unit: Option<GatherScatterUnit>,
    /// Hardware-prefetcher coverage table.
    pub prefetcher: Option<PrefetcherCoverage>,
    /// Bandwidth model.
    pub bandwidth: Option<BandwidthModel>,
    /// Line and geometry constants.
    pub line: Option<LineGeometry>,
}

impl MemoryHierarchy {
    /// Whether every table of design 6.2 is present for this target.
    // CEP:WHAT Reports table completeness of the feature set.
    // CEP:WHY Complete feature sets unlock all three transformations.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-camt
    #[must_use]
    pub fn complete(&self) -> bool {
        self.cache.is_some()
            && self.gs_unit.is_some()
            && self.prefetcher.is_some()
            && self.bandwidth.is_some()
            && self.line.is_some()
    }

    /// Prefetch variant for a reuse-distance estimate (design 6.4 variant
    /// selection): reuse beyond L3 maps to the non-temporal hint, beyond L2
    /// to T2-class, beyond L1 to T1-class, otherwise T0. `None` when the
    /// cache table is absent.
    // CEP:WHAT Maps a reuse-distance estimate to a prefetch variant.
    // CEP:WHY Design 6.4 derives variants from Memory Hierarchy feature
    //        sets instead of fixed target assumptions.
    // CEP:STATUS complete
    // CEP:FAILURE Returns None when the cache table is absent.
    // CEP:ASSUMES reuse_distance_bytes is the estimated reuse distance.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-camt
    // CEP:ID: CAMT-a03
    #[must_use]
    pub fn variant_for_reuse_distance(&self, reuse_distance_bytes: u64) -> Option<PrefetchVariant> {
        let cache = self.cache.as_ref()?;
        if reuse_distance_bytes >= u64::from(cache.l3_bytes) {
            return Some(PrefetchVariant::Nta);
        }
        if reuse_distance_bytes >= u64::from(cache.l2_bytes) {
            return Some(PrefetchVariant::T2);
        }
        if reuse_distance_bytes >= u64::from(cache.l1_bytes) {
            return Some(PrefetchVariant::T1);
        }
        Some(PrefetchVariant::T0)
    }
}

/// Prefetch variant classes (design 6.4 variant selection).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrefetchVariant {
    /// Temporal hint for L1-resident reuse distances.
    T0,
    /// Temporal hint for L2-resident reuse distances.
    T1,
    /// Temporal hint for L3-resident reuse distances.
    T2,
    /// Non-temporal hint for streaming reuse beyond L3.
    Nta,
}

/// Cost of one wide contiguous access of `bytes`, in cycles: the number of
/// touched lines times the L1 latency plus one issue slot (the local model
/// of design 6.7 cost accounting).
// CEP:WHAT Prices a wide contiguous access from the cache geometry.
// CEP:WHY Recipe selection compares this against gather retention cost.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; a zero line size is clamped to one byte.
// CEP:ASSUMES cache is the target cache geometry table.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a04
#[must_use]
pub fn wide_load_cost_cycles(cache: &CacheGeometry, bytes: u64) -> u64 {
    let line = u64::from(cache.line_size_bytes.max(1));
    let lines = (bytes + line - 1) / line;
    lines * u64::from(cache.l1_latency_cycles) + 1
}

/// A reference x86 AVX-512-class feature set used by tests and as a
/// documented model default. The numbers are model inputs, not claims about
/// a specific product.
// CEP:WHAT Builds the reference AVX-512-class feature set.
// CEP:WHY Tests and callers need a deterministic complete feature set.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Fault-suppress wide forms exist on this class (design 6.3).
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-camt
#[must_use]
pub fn reference_avx512_class() -> MemoryHierarchy {
    MemoryHierarchy {
        cache: Some(CacheGeometry {
            line_size_bytes: 64,
            l1_bytes: 32768,
            l1_latency_cycles: 4,
            l2_bytes: 1048576,
            l2_latency_cycles: 14,
            l3_bytes: 16777216,
            l3_latency_cycles: 40,
            tlb_reach_bytes: 4194304,
        }),
        gs_unit: Some(GatherScatterUnit {
            throughput_elements_per_cycle: 1.0,
            latency_cycles: 20,
            port_sharing_factor: 2.0,
            per_element_fallback_cost_cycles: 4,
            compare_select_speedup: Some(1.5),
        }),
        prefetcher: Some(PrefetcherCoverage {
            rules: vec![
                CoverageRule {
                    class: PrefetchClass::UnitStride,
                    max_working_set_bytes: 2097152,
                    covered: true,
                },
                CoverageRule {
                    class: PrefetchClass::ConstStride,
                    max_working_set_bytes: 1048576,
                    covered: false,
                },
                CoverageRule {
                    class: PrefetchClass::PointerChase,
                    max_working_set_bytes: u32::MAX,
                    covered: false,
                },
            ],
        }),
        bandwidth: Some(BandwidthModel {
            sustained_bytes_per_cycle: 32.0,
            headroom_fraction: 0.25,
        }),
        line: Some(LineGeometry {
            padding_granularity_bytes: 64,
            replication_coherence_threshold_threads: 8,
        }),
    }
}

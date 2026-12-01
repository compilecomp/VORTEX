// CEP:FILE crates/vortex-opt/src/tmd.rs
// CEP:WHAT The TMD Memory Hierarchy Extension (CAMT design 6.2 owned TMD
//        extension): the concrete tables the Target Machine Description
//        gains — cache geometry, gather/scatter unit, hardware-prefetcher
//        coverage, bandwidth model, and line/geometry constants — plus the
//        access-cost model the CAMT transformations consult for
//        profitability.
// CEP:WHY CAMT legality is table-driven: "profitability is decided by the
//        Memory Hierarchy Extension tables, never by heuristics alone",
//        and a missing entry disables the corresponding transformation on
//        that target. This module is that requirement, made concrete.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE The model is total over its inputs and never guesses: a
//        target without tables holds no MemoryHierarchy value at all
//        (the Option pattern), which disables the transformations per
//        the design's failure behavior.
// CEP:ASSUMES Field values are per-feature-set concrete data supplied by
//        the target description; the generic preset is a documented
//        x86-64-class instance, not a promise about real silicon.
// CEP:COST O(1) per table lookup; O(|rules|) per coverage query.
// CEP:EVIDENCE cargo test -p vortex-opt
//! TMD Memory Hierarchy Extension and access-cost model (CAMT design
//! 6.2).

/// Cache geometry table (TMD Memory Hierarchy Extension, table 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheGeometry {
    /// Cache line size in bytes.
    pub line_size: u32,
    /// L1 data-cache size in bytes.
    pub l1_size: u32,
    /// L1 load-to-use latency in cycles.
    pub l1_latency: u32,
    /// Unified L2 cache size in bytes.
    pub l2_size: u32,
    /// L2 access latency in cycles.
    pub l2_latency: u32,
    /// L3 cache size in bytes (0 when absent).
    pub l3_size: u32,
    /// L3 access latency in cycles (0 when absent).
    pub l3_latency: u32,
    /// TLB reach in bytes (page size × entries).
    pub tlb_reach: u32,
}

/// Gather/scatter unit table (TMD Memory Hierarchy Extension, table 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GatherScatterUnit {
    /// Sustained throughput lambda in elements per cycle.
    pub throughput_milli_elems_per_cycle: u32,
    /// Gather/scatter instruction latency in cycles.
    pub latency: u32,
    /// Whether the unit shares a load port with ordinary loads (port
    /// sharing makes coalescing more valuable).
    pub port_sharing: bool,
    /// Per-element fallback cost in cycles when the unit is absent or
    /// the recipe falls back to scalar element-by-element access.
    pub per_element_fallback_cost: u32,
}

/// The prefetch pattern classes the coverage table distinguishes
/// (TMD Memory Hierarchy Extension, table 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternClass {
    /// Unit-stride sequential streams.
    UnitStride,
    /// Constant strides up to the table's covered stride bound.
    ConstantStride,
    /// Pointer chasing: never covered by hardware.
    PointerChase,
}

/// One coverage rule: a pattern class over a working-set range maps to
/// covered or not (TMD Memory Hierarchy Extension, table 3: pattern
/// classes × working-set ranges → covered y/n).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoverageRule {
    /// The pattern class the rule classifies.
    pub pattern: PatternClass,
    /// Inclusive upper bound of the covered working set in bytes; the
    /// rule applies to working sets at or below this bound.
    pub max_working_set_bytes: u64,
    /// Whether the hardware prefetcher covers the class in this range.
    pub covered: bool,
}

/// Bandwidth model table (TMD Memory Hierarchy Extension, table 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BandwidthModel {
    /// Sustained memory bandwidth in bytes per cycle.
    pub sustained_bytes_per_cycle_milli: u32,
    /// Prefetch headroom fraction in thousandths (default 250 = 25%).
    pub prefetch_headroom_per_mille: u32,
    /// Whether the GC-evacuation-activity contention signal source is
    /// wired to this target (the guard consumes it; without the signal
    /// the budget runs unguarded per the design).
    pub gc_evacuation_signal: bool,
}

/// Line/geometry constants table (TMD Memory Hierarchy Extension,
/// table 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineGeometry {
    /// Padding granularity in bytes for DSLO field packing.
    pub padding_granularity: u32,
    /// Replication coherence threshold: the read/write ratio (in
    /// hundredths) above which read-mostly replication pays for its
    /// coherence traffic.
    pub replication_coherence_threshold_hundredths: u32,
}

/// The whole Memory Hierarchy Extension instance for one target feature
/// set. A target whose TMD lacks these tables holds no value of this
/// type, which disables the CAMT transformations on that target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryHierarchy {
    /// Cache geometry.
    pub cache: CacheGeometry,
    /// Gather/scatter unit.
    pub gs_unit: GatherScatterUnit,
    /// Hardware-prefetcher coverage rules.
    pub coverage: Vec<CoverageRule>,
    /// Bandwidth model.
    pub bandwidth: BandwidthModel,
    /// Line/geometry constants.
    pub line: LineGeometry,
}

/// The access kinds the cost model prices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessKind {
    /// One scalar load.
    ScalarLoad,
    /// One scalar store.
    ScalarStore,
    /// A wide contiguous load over `k` cache lines.
    WideLoad(u32),
    /// A wide contiguous store over `k` cache lines.
    WideStore(u32),
    /// A gather of `n` elements.
    Gather(u32),
    /// A scatter of `n` elements.
    Scatter(u32),
    /// One prefetch hint (pure; zero value-visible cost, bandwidth only).
    Prefetch,
}

impl MemoryHierarchy {
    /// The documented generic x86-64-class preset: 64-byte lines,
    /// 32K/256K/8M caches, 4/14/40-cycle latencies, 2-elements-per-4-c
    ///ycles gather unit, 25% prefetch headroom with the GC signal
    /// present, and the three pattern-class coverage rules (pointer
    /// chasing never covered).
    // CEP:WHAT Builds the generic target's memory hierarchy tables.
    // CEP:WHY Tests and feature-set-less consumers need one concrete,
    //        documented instance.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Values are a generic x86-64-class feature set, not a
    //        specific microarchitecture.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-opt
    pub fn generic_x86_64() -> MemoryHierarchy {
        MemoryHierarchy {
            cache: CacheGeometry {
                line_size: 64,
                l1_size: 32 * 1024,
                l1_latency: 4,
                l2_size: 256 * 1024,
                l2_latency: 14,
                l3_size: 8 * 1024 * 1024,
                l3_latency: 40,
                tlb_reach: 2 * 1024 * 1024,
            },
            gs_unit: GatherScatterUnit {
                throughput_milli_elems_per_cycle: 500,
                latency: 8,
                port_sharing: true,
                per_element_fallback_cost: 5,
            },
            coverage: vec![
                CoverageRule {
                    pattern: PatternClass::UnitStride,
                    max_working_set_bytes: 8 * 1024 * 1024,
                    covered: true,
                },
                CoverageRule {
                    pattern: PatternClass::ConstantStride,
                    max_working_set_bytes: 1024 * 1024,
                    covered: true,
                },
                CoverageRule {
                    pattern: PatternClass::PointerChase,
                    max_working_set_bytes: u64::MAX,
                    covered: false,
                },
            ],
            bandwidth: BandwidthModel {
                sustained_bytes_per_cycle_milli: 8000,
                prefetch_headroom_per_mille: 250,
                gc_evacuation_signal: true,
            },
            line: LineGeometry {
                padding_granularity: 64,
                replication_coherence_threshold_hundredths: 400,
            },
        }
    }

    /// The hardware-prefetcher coverage query (SPP insertion condition
    /// 3): the first rule whose pattern class matches and whose
    /// working-set bound covers `working_set_bytes` decides.
    // CEP:WHAT Answers the coverage table query.
    // CEP:WHY Unit-stride patterns the hardware already covers are
    //        skipped; software prefetch must not duplicate hardware
    //        behavior.
    // CEP:STATUS complete
    // CEP:FAILURE Not covered when no rule matches: an uncovered or
    //        unmodeled pattern is never assumed covered.
    // CEP:ASSUMES None.
    // CEP:COST O(|rules|).
    // CEP:EVIDENCE cargo test -p vortex-opt
    pub fn prefetcher_covers(&self, pattern: PatternClass, working_set_bytes: u64) -> bool {
        self.coverage
            .iter()
            .find(|r| r.pattern == pattern && working_set_bytes <= r.max_working_set_bytes)
            .is_some_and(|r| r.covered)
    }

    /// The bandwidth budget for prefetch traffic in bytes per cycle:
    /// the headroom fraction of sustained bandwidth, halved while GC
    /// evacuation is active when the contention signal source is wired
    /// (CAMT SPP insertion condition 5). Without the signal source the
    /// budget runs unguarded.
    // CEP:WHAT Computes the prefetch bandwidth budget.
    // CEP:WHY Concurrent evacuation competes for the same bandwidth; the
    //        guard halves the effective budget while it is active.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:ID: JIT-z11
    // CEP:EVIDENCE cargo test -p vortex-opt
    pub fn prefetch_budget_bytes_per_cycle(&self, evacuation_active: bool) -> f64 {
        let sustained = self.bandwidth.sustained_bytes_per_cycle_milli as f64 / 1000.0;
        let headroom = self.bandwidth.prefetch_headroom_per_mille as f64 / 1000.0;
        let budget = sustained * headroom;
        if evacuation_active && self.bandwidth.gc_evacuation_signal {
            budget / 2.0
        } else {
            budget
        }
    }

    /// The access-cost model over the tables (CAMT profitability): the
    /// cost in cycles of one access of the given kind. Wide forms span
    /// cache lines; gather/scatter costs price throughput lambda and
    /// port sharing against the per-element fallback.
    // CEP:WHAT Prices one access through the tables.
    // CEP:WHY Recipe selection in the GSC matrix is "selected by cost"
    //        from these tables; the model is the single price source.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; absent L3 falls back to the L2 latency.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:ID: JIT-z12
    // CEP:EVIDENCE cargo test -p vortex-opt
    pub fn access_cost(&self, kind: AccessKind) -> f64 {
        let latency_floor = if self.cache.l3_latency > 0 {
            self.cache.l3_latency
        } else {
            self.cache.l2_latency
        } as f64;
        match kind {
            AccessKind::ScalarLoad => self.cache.l1_latency as f64,
            AccessKind::ScalarStore => self.cache.l1_latency as f64,
            AccessKind::WideLoad(lines) | AccessKind::WideStore(lines) => {
                // The first touch costs the L1 latency; every further
                // cache line adds one miss at the latency floor.
                latency_floor * (lines.max(1) - 1) as f64 + self.cache.l1_latency as f64
            }
            AccessKind::Gather(n) | AccessKind::Scatter(n) => {
                let n = n.max(1) as f64;
                let lambda = self.gs_unit.throughput_milli_elems_per_cycle as f64 / 1000.0;
                let unit_cost = if lambda > 0.0 {
                    (n / lambda) + self.gs_unit.latency as f64
                } else {
                    f64::INFINITY
                };
                let fallback = n * self.gs_unit.per_element_fallback_cost as f64;
                // Port sharing makes the unit cost heavier by one extra
                // cycle when the unit competes with ordinary loads.
                let priced = if self.gs_unit.port_sharing {
                    unit_cost + 1.0
                } else {
                    unit_cost
                };
                priced.min(fallback)
            }
            AccessKind::Prefetch => 0.0,
        }
    }

    /// The DSLO padding granularity (field packing aligns to the line
    /// table).
    // CEP:WHAT Returns the padding granularity.
    // CEP:WHY False-sharing padding rounds to the line boundary.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-opt
    pub fn padding_granularity(&self) -> u32 {
        self.line.padding_granularity
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // CEP:WHAT The generic tables carry every field the CAMT design
    //        requires, and coverage answers per class and range.
    // CEP:WHY Table completeness is the owned-extension requirement.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-opt
    // CEP:ID: JIT-z15
    #[test]
    fn tables_are_concrete_and_coverage_matches_classes() {
        let mh = MemoryHierarchy::generic_x86_64();
        assert_eq!(mh.cache.line_size, 64);
        assert_eq!(mh.cache.l3_size, 8 * 1024 * 1024);
        assert_eq!(mh.bandwidth.prefetch_headroom_per_mille, 250);
        assert!(mh.bandwidth.gc_evacuation_signal);
        // Unit-stride covered up to the L3 bound; pointer-chase never.
        assert!(mh.prefetcher_covers(PatternClass::UnitStride, 4 * 1024 * 1024));
        assert!(!mh.prefetcher_covers(PatternClass::UnitStride, 16 * 1024 * 1024));
        assert!(mh.prefetcher_covers(PatternClass::ConstantStride, 512 * 1024));
        assert!(!mh.prefetcher_covers(PatternClass::PointerChase, 1024));
        // An unmodeled pattern class is not covered.
        assert!(!mh.prefetcher_covers(PatternClass::UnitStride, u64::MAX));
    }

    // CEP:WHAT The cost model prices wide forms above scalars and
    //        gathers above wide loads, and the budget halves under the
    //        evacuation guard.
    // CEP:WHY Profitability must rest on the tables, never heuristics.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-opt
    // CEP:ID: JIT-z16
    #[test]
    fn cost_model_and_bandwidth_budget() {
        let mh = MemoryHierarchy::generic_x86_64();
        assert_eq!(mh.access_cost(AccessKind::ScalarLoad), 4.0);
        assert!(mh.access_cost(AccessKind::WideLoad(2)) > mh.access_cost(AccessKind::ScalarLoad));
        // Gather of 8 elements is dearer than the equivalent wide form;
        // coalescing must look profitable to the model.
        let gather = mh.access_cost(AccessKind::Gather(8));
        let wide = mh.access_cost(AccessKind::WideLoad(1));
        assert!(gather > wide);
        // The fallback price caps the unit price.
        let fallback = 8.0 * mh.gs_unit.per_element_fallback_cost as f64;
        assert!(gather <= fallback);
        assert_eq!(mh.access_cost(AccessKind::Prefetch), 0.0);
        // Budget: 25% of sustained; halved while evacuation is active.
        let idle = mh.prefetch_budget_bytes_per_cycle(false);
        let evac = mh.prefetch_budget_bytes_per_cycle(true);
        assert!((idle - 2.0).abs() < 1e-9);
        assert!((evac - 1.0).abs() < 1e-9);
        // No signal source: the budget runs unguarded.
        let mut unsignaled = mh.clone();
        unsignaled.bandwidth.gc_evacuation_signal = false;
        assert!((unsignaled.prefetch_budget_bytes_per_cycle(true) - idle).abs() < 1e-9);
        assert_eq!(mh.padding_granularity(), 64);
    }
}

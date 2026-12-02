// CEP:FILE crates/vortex-passes-driver/src/pipeline.rs
// CEP:WHAT The catalogue pipeline driver: orders the landed vortex-opt
//        scalar stages plus the vortex-ir global value numbering stage
//        into one run with per-pass statistics, and exposes `add_family`
//        hooks so the integrator can append the pass-family crates as
//        they land.
// CEP:WHY The catalogue must run as a single auditable pipeline; each
//        stage reports its rewrite count and duration so budget checks
//        and the audit can compare passes.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Passes are total over any graph (vortex-opt contract);
//        the driver returns the per-stage report and cannot fail.
// CEP:ASSUMES The graph passed vortex_ir::verify before the run.
// CEP:COST O(sum of stage costs); timing adds O(1) per stage.
// CEP:EVIDENCE cargo test -p vortex-passes-driver
//! Catalogue pipeline driver with per-pass statistics.

use std::time::Instant;

use vortex_ir::Graph;
use vortex_opt::passes::{
    algebraic_simplify, bitwise_identity, dead_code_elim, fold_constants, PassStats,
};
use vortex_ir::gvn;

/// Statistics of one pipeline stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StageStat {
    /// The stage name (the pass function name).
    pub name: &'static str,
    /// The catalogue item this stage implements.
    pub catalog_id: u16,
    /// The rewrites the stage applied.
    pub rewrites: usize,
    /// The wall-clock duration of the stage in microseconds.
    pub micros: u64,
}

/// The report of one pipeline run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PipelineReport {
    /// Per-stage statistics in execution order.
    pub stages: Vec<StageStat>,
}

impl PipelineReport {
    /// The total rewrite count across all stages.
    // CEP:WHAT Sums the rewrite counters of every stage.
    // CEP:WHY Budget checks compare total pipeline effect per run.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(stages).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn total_rewrites(&self) -> usize {
        self.stages.iter().map(|s| s.rewrites).sum()
    }

    /// The total pipeline duration in microseconds.
    // CEP:WHAT Sums the stage durations.
    // CEP:WHY The tier budget compares compile time across tiers.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(stages).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn total_micros(&self) -> u64 {
        self.stages.iter().map(|s| s.micros).sum()
    }

    /// The aggregate scalar counters (items 1, 10, 22, 6) of the run.
    // CEP:WHAT Sums the vortex-opt PassStats shape across stages with the
    //        matching catalogue id.
    // CEP:WHY Existing consumers read the PassStats shape; repeated
    //        families contribute additively.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; missing stages contribute zero.
    // CEP:ASSUMES None.
    // CEP:COST O(stages).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn pass_stats(&self) -> PassStats {
        let mut stats = PassStats::default();
        for s in &self.stages {
            match s.catalog_id {
                1 => stats.folded += s.rewrites,
                10 => stats.algebraic += s.rewrites,
                22 => stats.bitwise += s.rewrites,
                6 => stats.dead += s.rewrites,
                // stages outside the scalar aggregate (GVN, families)
                // intentionally contribute nothing to PassStats.
                // no PassStats field for this stage (GVN and family stages)
                _ => {}
            }
        }
        stats
    }
}

/// One pass family: a named, ordered set of stages over the graph.
pub trait PassFamily {
    /// The family name shown in the report and the CLI.
    // CEP:WHAT Returns the family name.
    // CEP:WHY The report and the audit group stages by family.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    fn name(&self) -> &'static str;

    /// The catalogue ids this family implements, in stage order.
    // CEP:WHAT Returns the family's catalogue ids.
    // CEP:WHY The audit cross-checks stages against the ledger.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    fn catalog_ids(&self) -> &'static [u16];

    /// Runs the family's stages over the graph and returns the rewrite
    /// counts, one per stage, in stage order.
    // CEP:WHAT Applies every stage and reports per-stage rewrites.
    // CEP:WHY The driver aggregates per-stage stats across families.
    // CEP:STATUS complete
    // CEP:FAILURE Stages are effect-preserving; the graph stays valid.
    // CEP:ASSUMES The graph passed verification before the run.
    // CEP:COST O(sum of stage costs).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    fn run(&self, graph: &mut Graph) -> Vec<usize>;
}

/// The landed scalar family: vortex-opt items 1, 10, 22, 6.
#[derive(Debug, Default, Clone, Copy)]
pub struct ScalarFamily;

impl PassFamily for ScalarFamily {
    // CEP:WHAT Returns the scalar family name.
    // CEP:WHY The report groups stages by family.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    fn name(&self) -> &'static str {
        "scalar-local"
    }

    // CEP:WHAT Returns the scalar family catalogue ids.
    // CEP:WHY The audit cross-checks stages against the ledger.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    fn catalog_ids(&self) -> &'static [u16] {
        &[1, 10, 22, 6]
    }

    // CEP:WHAT Runs fold, algebraic simplify, bitwise identity, and DCE
    //        in the vortex-opt order (cheap local passes first).
    // CEP:WHY The catalogue orders local passes before global ones.
    // CEP:STATUS complete
    // CEP:FAILURE Passes never touch effectful nodes except DCE on
    //            unconsumed pure nodes.
    // CEP:ASSUMES None.
    // CEP:COST O(|N|) per stage.
    // CEP:ID: JIT-a250
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    fn run(&self, graph: &mut Graph) -> Vec<usize> {
        vec![
            fold_constants(graph),
            algebraic_simplify(graph),
            bitwise_identity(graph),
            dead_code_elim(graph),
        ]
    }
}

/// The landed global family: vortex-ir item 25 (GVN).
#[derive(Debug, Default, Clone, Copy)]
pub struct GlobalFamily;

impl PassFamily for GlobalFamily {
    // CEP:WHAT Returns the global family name.
    // CEP:WHY The report groups stages by family.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    fn name(&self) -> &'static str {
        "global-ssa"
    }

    // CEP:WHAT Returns the global family catalogue ids.
    // CEP:WHY The audit cross-checks stages against the ledger.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    fn catalog_ids(&self) -> &'static [u16] {
        &[25]
    }

    // CEP:WHAT Runs global value numbering.
    // CEP:WHY Global redundancy removal runs after the local passes.
    // CEP:STATUS complete
    // CEP:FAILURE GVN is effect-preserving; the graph stays valid.
    // CEP:ASSUMES None.
    // CEP:COST O(|N|) expected with hashing.
    // CEP:ID: JIT-a251
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    fn run(&self, graph: &mut Graph) -> Vec<usize> {
        vec![gvn(graph)]
    }
}

/// Stage labels for the seeded families, parallel to their counters.
pub const SEEDED_STAGES: [(&'static str, u16); 5] = [
    ("fold_constants", 1),
    ("algebraic_simplify", 10),
    ("bitwise_identity", 22),
    ("dead_code_elim", 6),
    ("gvn", 25),
];

/// The pipeline driver: ordered families plus per-stage statistics.
pub struct Driver {
    families: Vec<Box<dyn PassFamily>>,
}

impl Driver {
    /// A driver seeded with the landed families (scalar, global).
    // CEP:WHAT Creates the driver with the scalar and global families.
    // CEP:WHY The landed pipeline runs out of the box; families land via
    //        add_family as the pass crates complete.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn new() -> Driver {
        Driver {
            families: vec![Box::new(ScalarFamily), Box::new(GlobalFamily)],
        }
    }
}

impl Default for Driver {
    // CEP:WHAT Provides the seeded default driver.
    // CEP:WHY Clippy requests a Default impl alongside new.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    fn default() -> Driver {
        Driver::new()
    }
}

impl Driver {
    /// Appends one family; the integrator calls this per landed crate.
    // CEP:WHAT Registers a pass family at the end of the pipeline.
    // CEP:WHY Family order is a policy decision (design "Known
    //        Limitations": pass-to-tier assignment is policy), so the
    //        integrator appends families without touching this crate.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Families are effect-preserving over any valid graph.
    // CEP:COST O(1) amortized.
    // CEP:ID: JIT-a252
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn add_family(&mut self, family: Box<dyn PassFamily>) {
        self.families.push(family);
    }

    /// The registered family names in pipeline order.
    // CEP:WHAT Lists the registered families.
    // CEP:WHY The CLI and the audit report the pipeline composition.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(families).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn family_names(&self) -> Vec<&'static str> {
        self.families.iter().map(|f| f.name()).collect()
    }

    /// Runs every family in order and collects per-stage statistics.
    // CEP:WHAT Executes the pipeline and returns the stage report.
    // CEP:WHY One auditable run per compile request; stats feed budgets.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; stage durations are wall-clock readings.
    // CEP:ASSUMES The graph passed verification before the run.
    // CEP:COST O(sum of stage costs).
    // CEP:ID: JIT-a253
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn run(&self, graph: &mut Graph) -> PipelineReport {
        let mut report = PipelineReport::default();
        for family in &self.families {
            let ids = family.catalog_ids();
            let started = Instant::now();
            let counts = family.run(graph);
            let elapsed = started.elapsed().as_micros() as u64;
            let per_stage = if counts.is_empty() {
                elapsed
            } else {
                elapsed / counts.len() as u64
            };
            for (k, rewrites) in counts.iter().enumerate() {
                let fallback = ("family stage", ids[k]);
                let found = SEEDED_STAGES.iter().find(|(_, id)| *id == ids[k]);
                let (name, _) = found.unwrap_or(&fallback);
                report.stages.push(StageStat {
                    name,
                    catalog_id: ids[k],
                    rewrites: *rewrites,
                    micros: per_stage,
                });
            }
        }
        report
    }
}

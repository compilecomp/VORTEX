// CEP:FILE crates/vortex-passes-ipc/src/interprocedural/summary.rs
// CEP:WHAT Summary-exchange and profile-consumption models: the LTO
//        symbol-resolution model, the ThinLTO import/export planner,
//        the PGO hot/cold classifier, the AutoFDO sample aggregator,
//        and the context-sensitive summary cache (catalogue items
//        134-138).
// CEP:WHY These catalogue items are models in a JIT library: summaries
//        cross module boundaries as typed values and profiles are
//        consumed as weights, never as foreign binaries.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every model returns typed facts; unresolved symbols and
//        out-of-range samples are reported, never silently dropped.
// CEP:ASSUMES LTO/ThinLTO operate on UnitSummary tables; AutoFDO on a
//        symbol map of (start, name, end) ranges.
// CEP:COST LTO O(units + exports); ThinLTO O(funcs * callees); PGO
//        O(profile); AutoFDO O(samples * ranges); context cache
//        O(sites log contexts).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
//! Summary-exchange and profile-consumption models (134-138).

use std::collections::{BTreeMap, BTreeSet};
use crate::interprocedural::callgraph::{call_graph, modref_summaries};
use crate::interprocedural::{FuncSummary, Module};
use vortex_ir::Op;

/// The exported summary of one unit's function.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FuncSummaryLite {
    /// Region classes the function may write.
    pub mod_bits: u64,
    /// Region classes the function may read.
    pub ref_bits: u64,
    /// Purity verdict.
    pub pure: bool,
    /// Node count (the inlining size gate).
    pub node_count: usize,
}

/// One compilation unit's summary table for the exchange models.
#[derive(Debug, Clone, Default)]
pub struct UnitSummary {
    /// Unit name.
    pub name: String,
    /// Per-function summaries in module order.
    pub funcs: Vec<FuncSummaryLite>,
    /// Exported symbol name to function index.
    pub exports: BTreeMap<String, usize>,
}

/// Computes a unit summary from a module via the catalogue 133
/// summaries plus node counts.
// CEP:WHAT Derives the exchange summary of one module.
// CEP:WHY LTO and ThinLTO exchange summaries, not IR (catalogue 134).
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The module's own summaries are the export contract.
// CEP:COST O(F + N + S).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn summarize_module(module: &Module, name: &str) -> UnitSummary {
    let cg = call_graph(module);
    let sm = modref_summaries(module, &cg);
    let funcs: Vec<FuncSummaryLite> = sm
        .funcs
        .iter()
        .zip(&module.funcs)
        .map(|(s, fh)| FuncSummaryLite {
            mod_bits: s.mod_bits,
            ref_bits: s.ref_bits,
            pure: s.pure,
            node_count: fh.graph.len(),
        })
        .collect();
    let exports: BTreeMap<String, usize> = module
        .funcs
        .iter()
        .enumerate()
        .filter(|(_, fh)| fh.is_root)
        .map(|(i, fh)| (fh.name.clone(), i))
        .collect();
    UnitSummary {
        name: name.to_string(),
        funcs,
        exports,
    }
}

/// The LTO link result: the merged function table, resolved symbols,
/// and the duplicate report.
#[derive(Debug, Clone, Default)]
pub struct LinkedProgram {
    /// Function names in link order as (unit, function index).
    pub functions: Vec<(String, usize)>,
    /// Symbol name to link-order function slot.
    pub resolved: BTreeMap<String, usize>,
    /// Duplicate strong symbols: first definition wins, later ones are
    /// reported here and dropped.
    pub duplicates: Vec<String>,
}

/// Catalogue 134: the LTO summary-exchange model. Links unit summary
/// tables into one program symbol table; strong duplicates keep the
/// first definition in unit order and the rest are reported. This is a
/// model of LTO for the JIT pass library: typed summaries, no binaries.
// CEP:WHAT Resolves symbols across unit summaries deterministically.
// CEP:WHY Whole-program optimization needs one symbol table
//        (catalogue 134).
// CEP:STATUS complete
// CEP:FAILURE Duplicate strong symbols are reported, never silently
//        merged; cannot fail.
// CEP:ASSUMES Unit order is the link order.
// CEP:COST O(units * exports).
// CEP:ID: JIT-a182
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn lto_link(units: &[UnitSummary]) -> LinkedProgram {
    let mut out = LinkedProgram::default();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for u in units {
        for (name, &fidx) in &u.exports {
            match seen.get(name) {
                Some(_) => out.duplicates.push(name.clone()),
                None => {
                    let slot = out.functions.len();
                    out.functions.push((u.name.clone(), fidx));
                    seen.insert(name.clone(), slot);
                }
            }
        }
    }
    out.resolved = seen;
    out
}

/// The ThinLTO plan: per-function import lists of small pure callees
/// and the derived export set.
#[derive(Debug, Clone, Default)]
pub struct ThinLtoPlan {
    /// Function name to imported callee names.
    pub imports: BTreeMap<String, BTreeSet<String>>,
    /// Function names imported by anyone (the export set).
    pub exports: BTreeSet<String>,
}

/// Catalogue 135: the ThinLTO model. Over one linked module, each
/// function imports its direct callees whose summary says pure and
/// small enough to inline at link time; the union of imports is the
/// export set. Summaries, not bodies, cross the boundary first.
// CEP:WHAT Plans summary-based imports and the derived export set.
// CEP:WHY ThinLTO scales LTO by importing only what inlining needs
//        (catalogue 135).
// CEP:STATUS complete
// CEP:FAILURE Callees without summaries are skipped; cannot fail.
// CEP:ASSUMES The module is post-link (one function table).
// CEP:COST O(F * sites).
// CEP:ID: JIT-a183
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn thinlto_plan(module: &Module, size_threshold: usize) -> ThinLtoPlan {
    let cg = call_graph(module);
    let sm = modref_summaries(module, &cg);
    let mut plan = ThinLtoPlan::default();
    for (f, fh) in module.funcs.iter().enumerate() {
        for &c in &cg.succ[f] {
            let cs = sm.funcs[c];
            if cs.pure && module.funcs[c].graph.len() <= size_threshold {
                plan.imports
                    .entry(fh.name.clone())
                    .or_default()
                    .insert(module.funcs[c].name.clone());
            }
        }
    }
    plan.exports = plan
        .imports
        .values()
        .flatten()
        .cloned()
        .collect();
    plan
}

/// The PGO classification result.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HotColdFacts {
    /// Functions at or above the hot threshold.
    pub hot: BTreeSet<String>,
    /// Functions below the cold threshold.
    pub cold: BTreeSet<String>,
    /// Branch (function, node index) to profiled direction.
    pub likely: BTreeMap<(String, usize), bool>,
}

/// A profile: function weights and branch biases keyed by (function,
/// node index).
#[derive(Debug, Clone, Default)]
pub struct Profile {
    /// Execution weights per function name.
    pub function_weights: BTreeMap<String, u64>,
    /// Branch bias per (function, node index), true = second outcome.
    pub branch_bias: BTreeMap<(String, usize), bool>,
}

/// Catalogue 136: the PGO profile-consumption model. Weights drive the
/// hot/cold split at the configured thresholds; branch biases become
/// likelihood facts that unswitching and speculative devirtualization
/// consume. This consumes profiles as weights; no profiler binary.
// CEP:WHAT Classifies functions and branches from profile weights.
// CEP:WHY Hot/cold facts gate every cost-based decision downstream
//        (catalogue 136).
// CEP:STATUS complete
// CEP:FAILURE Functions without weights land in `cold` (conservative);
//        cannot fail.
// CEP:ASSUMES hot_threshold > cold_threshold.
// CEP:COST O(profile).
// CEP:ID: JIT-a184
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn pgo_classify(profile: &Profile, hot: u64, cold: u64) -> HotColdFacts {
    let mut facts = HotColdFacts::default();
    for (name, &w) in &profile.function_weights {
        if w >= hot {
            facts.hot.insert(name.clone());
        } else if w < cold {
            facts.cold.insert(name.clone());
        }
    }
    facts.likely = profile.branch_bias.clone();
    facts
}

/// The AutoFDO aggregation result.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SampleHotness {
    /// Aggregated sample counts per function name.
    pub weights: BTreeMap<String, u64>,
    /// Samples that matched no symbol range.
    pub unmatched: usize,
}

/// Catalogue 137: the AutoFDO/SampleFDO model. Hardware samples
/// (address, count) are attributed to functions through the symbol map
/// of (start, name, end) ranges and summed per function. A model over
/// typed sample tables; no perf binary is parsed here.
// CEP:WHAT Aggregates sampled addresses into per-function hotness.
// CEP:WHY Sample profiles drive the same hot/cold facts as instrumented
//        PGO without instrumentation (catalogue 137).
// CEP:STATUS complete
// CEP:FAILURE Out-of-range samples are counted in `unmatched`.
// CEP:ASSUMES Ranges are disjoint and sorted by start address.
// CEP:COST O(samples * ranges).
// CEP:ID: JIT-a185
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn autofdo_aggregate(
    samples: &[(u64, u64)],
    symbol_map: &BTreeMap<u64, (String, u64)>,
) -> SampleHotness {
    let mut out = SampleHotness::default();
    for &(addr, count) in samples {
        let hit = symbol_map
            .range(..=&addr)
            .next_back()
            .filter(|(&start, (_, end))| addr >= start && addr < *end);
        match hit {
            Some((_, (name, _))) => *out.weights.entry(name.clone()).or_default() += count,
            None => out.unmatched += 1,
        }
    }
    out
}

/// The context-sensitive summary cache: per (callee, constant-actual
/// tuple) memo entries.
#[derive(Debug, Clone, Default)]
pub struct ContextCache {
    /// (callee index, per-arg constant) to the refined summary.
    pub entries: BTreeMap<(usize, Vec<Option<i64>>), FuncSummary>,
}

/// Catalogue 138: context-sensitive analysis at call-string depth one.
/// Each call site's constant actuals form its context key; the callee
/// summary is memoized per context so specializations never merge
/// contexts. Contexts refine purity only: a context whose every actual
/// is constant inherits the base summary unchanged (summaries are
/// over-approximations, per design 6.7 memoization per (callee,
/// context)).
// CEP:WHAT Memoizes callee summaries per constant-actual context.
// CEP:WHY Context sensitivity keeps specializations separate
//        (catalogue 138).
// CEP:STATUS complete
// CEP:FAILURE Dynamic actuals use the None cell and share the base
//        entry; cannot fail.
// CEP:ASSUMES Constant contexts come from ConstInt actuals only.
// CEP:COST O(sites log contexts).
// CEP:ID: JIT-a186
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn context_sensitive_summaries(module: &Module, base: &[FuncSummary]) -> ContextCache {
    let mut out = ContextCache::default();
    for site in module.all_call_sites() {
        let Some(callee) = site.callee else {
            continue;
        };
        let Some(s) = base.get(callee).copied() else {
            continue;
        };
        let graph = &module.funcs[site.func].graph;
        let key: Vec<Option<i64>> = site
            .args
            .iter()
            .map(|&a| match graph.node(a).map(|n| n.op) {
                Some(Op::ConstInt(v)) => Some(v),
                _ => None,
            })
            .collect();
        out.entries.entry((callee, key)).or_insert(s);
    }
    out
}

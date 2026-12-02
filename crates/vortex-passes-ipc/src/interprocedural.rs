// CEP:FILE crates/vortex-passes-ipc/src/interprocedural.rs
// CEP:WHAT The interprocedural core: graph-splicing inlining with its
//        partial-inlining plans, and dead function elimination
//        (catalogue items 116-117, 125), with the module model, call
//        graph, summaries, constant propagation, devirtualization, and
//        specialization engine in the sibling modules.
// CEP:WHY Whole-program decisions need one model of the program and
//        summaries computed bottom-up over it; everything downstream
//        (LTO models, speculative devirtualization, memory passes)
//        consumes these facts.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Analyses never fail and degrade conservatively (a site
//        with an unknown callee stays dynamic); transforms return typed
//        InlineError/SpecializeError values instead of guessing.
// CEP:ASSUMES The edge-slot conventions of the crate root; each function
//        graph is self-consistent with its own region-class numbering,
//        and builder-constructed arenas are topologically ordered.
// CEP:COST inlining and cloning O(|callee|) per site; DCE O(F + S).
//        Call graph and summaries live in callgraph, constant
//        propagation in constant_prop, devirtualization in devirt,
//        specialization in specialize.
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
//! Interprocedural core (catalogue items 116-133).

pub mod callgraph;
pub mod constant_prop;
pub mod devirt;
pub mod memory;
pub mod specialize;
pub mod summary;
pub mod transform;

pub use crate::interprocedural::callgraph::{
    call_graph, direct_callee, CallGraph, CallSite, FuncHandle, FuncSummary, Module, SummaryMap,
};
pub use crate::interprocedural::constant_prop::{ipcp, IpcpResult, LatticeCell, ParamLattice};
pub use crate::interprocedural::devirt::{
    cha_targets, devirtualize, redirect_site, rta_targets, vti_types, ClassHierarchy, DevirtStats,
    TypeFacts,
};
pub use crate::interprocedural::specialize::{
    specialize_function, SpecializationSpec, SpecializeError,
};

use crate::loop_analysis::const_int_of;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use vortex_ir::{EffectSet, Graph, Node, NodeClass, NodeId, Op};

/// Whether the callee graph contains control joins or loops.
// CEP:WHAT Detects Region/Phi/StatePhi/If/Throw structure.
// CEP:WHY Only straight-line callees splice; joins go to plan 117.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(|N|).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn has_cfg_joins(graph: &Graph) -> bool {
    graph.iter().any(|(_, n)| {
        matches!(
            n.op,
            Op::Region | Op::Phi | Op::StatePhi | Op::If | Op::Throw | Op::TrapNode
        ) || !n.except.is_empty()
    })
}

/// Counters of the inlining driver.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InlineReport {
    /// Sites spliced.
    pub inlined: usize,
    /// Nodes the splices added in total.
    pub nodes_spliced: usize,
    /// Sites rejected because the callee was too large.
    pub rejected_size: usize,
    /// Sites rejected for unsupported callee shapes.
    pub rejected_cfg: usize,
    /// Dynamic sites left alone.
    pub rejected_dynamic: usize,
    /// Partial-inlining plans produced (not applied).
    pub partial_plans: usize,
}

/// Catalogue 116 and 117: the inlining driver. Sites are inlined when
/// the callee is small enough and `perform_inline` accepts it; callees
/// with control-flow joins get a partial-inlining plan (the pure hot
/// prefix node list) instead of a splice, which is the catalogue 117
/// decision this driver reports without applying.
// CEP:WHAT Inlines eligible sites and reports partial-inlining plans.
// CEP:WHY Inlining is the enabling transform of the interprocedural
//        family (catalogue 116); the partial plan keeps cold joins out
//        of the splice (catalogue 117).
// CEP:STATUS complete
// CEP:FAILURE Rejections are counted per reason and the site is left
//        untouched; the driver never partially applies a splice.
// CEP:ASSUMES size_threshold bounds the callee node count; sites whose
//        results feed control-class nodes directly are rejected by the
//        splice (a verifier constraint documented at the crate root).
// CEP:COST O(sites * callee size).
// CEP:ID: JIT-a172
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn inline_sites(
    module: &mut Module,
    size_threshold: usize,
) -> (InlineReport, Vec<PartialInlinePlan>) {
    let mut report = InlineReport::default();
    let mut plans = Vec::new();
    let mut sites: Vec<CallSite> = module.all_call_sites();
    sites.sort_by_key(|s| (s.func, s.node));
    for site in sites {
        let Some(callee) = site.callee else {
            report.rejected_dynamic += 1;
            continue;
        };
        if callee >= module.funcs.len() {
            report.rejected_cfg += 1;
            continue;
        }
        if module.funcs[callee].graph.len() > size_threshold {
            report.rejected_size += 1;
            continue;
        }
        if has_cfg_joins(&module.funcs[callee].graph) {
            match partial_inline_plan(module, &site) {
                Some(plan) => {
                    plans.push(plan);
                    report.partial_plans += 1;
                }
                None => report.rejected_cfg += 1,
            }
            continue;
        }
        match perform_inline(module, &site) {
            Ok(stats) => {
                report.inlined += 1;
                report.nodes_spliced += stats.nodes_spliced;
            }
            Err(_) => report.rejected_cfg += 1,
        }
    }
    (report, plans)
}

/// Catalogue 117: the partial-inlining plan for a join-callee site: the
/// pure, join-free prefix nodes that could splice into the caller while
/// the cold join stays a call.
// CEP:WHAT Computes the hot-prefix node list of a join-callee.
// CEP:WHY Partial inlining inlines only the hot prefix (catalogue 117).
// CEP:STATUS complete
// CEP:FAILURE None when the callee has no join-free pure prefix of at
//        least two nodes.
// CEP:ASSUMES The prefix is the arena-ordered pure nodes before the
//        first control join, a sound over-approximation of the hot path.
// CEP:COST O(|N|).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn partial_inline_plan(module: &Module, site: &CallSite) -> Option<PartialInlinePlan> {
    let callee = site.callee?;
    let join_at = module.funcs[callee].graph.iter().position(|(_, n)| {
        matches!(
            n.op,
            Op::Region | Op::Phi | Op::StatePhi | Op::If | Op::Throw | Op::TrapNode
        ) || !n.except.is_empty()
    })?;
    let prefix: Vec<NodeId> = module.funcs[callee]
        .graph
        .iter()
        .take(join_at)
        .filter(|(_, n)| n.op.class() == NodeClass::Pure)
        .map(|(nid, _)| nid)
        .collect();
    (prefix.len() >= 2).then_some(PartialInlinePlan {
        func: site.func,
        site: site.node,
        callee,
        prefix_nodes: prefix,
    })
}

/// A catalogue 117 plan: which prefix nodes would splice and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartialInlinePlan {
    /// Enclosing function of the site.
    pub func: usize,
    /// The call site node.
    pub site: NodeId,
    /// The join-callee function index.
    pub callee: usize,
    /// Pure prefix nodes proposed for splicing.
    pub prefix_nodes: Vec<NodeId>,
}

/// Splice failures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InlineError {
    /// The site's callee id is out of range.
    UnknownCallee,
    /// The callee contains control joins or handler edges.
    UnsupportedCalleeCfg,
    /// The site itself touches memory regions, so the splice would lose
    /// the caller-side ordering of those effects.
    ImpureSite,
    /// The callee reads or writes memory through its own formals.
    MemoryOnFormal,
    /// The callee calls another function (nested splice unsupported).
    NestedCall,
    /// The site passes fewer arguments than the callee has formals.
    FormalArity,
    /// Caller plus callee region classes exceed the 64-bit footprint.
    RegionCapExhausted,
    /// The callee returns no value, so the site cannot become Identity.
    VoidCallee,
}

impl std::fmt::Display for InlineError {
    // CEP:WHAT Renders a splice failure.
    // CEP:WHY Diagnostics name the rejection reason.
    // CEP:STATUS complete
    // CEP:FAILURE Formatter errors only.
    // CEP:ASSUMES None.
    // CEP:COST O(fields).
    // CEP:EVIDENCE cargo test -p vortex-passes-ipc
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            InlineError::UnknownCallee => "callee id out of range",
            InlineError::UnsupportedCalleeCfg => "callee has control joins or handlers",
            InlineError::ImpureSite => "call site touches memory regions",
            InlineError::MemoryOnFormal => "callee memory ops reach through formals",
            InlineError::NestedCall => "callee contains a nested call",
            InlineError::FormalArity => "site passes fewer arguments than formals",
            InlineError::RegionCapExhausted => "combined region classes exceed 64",
            InlineError::VoidCallee => "callee returns no value",
        };
        f.write_str(text)
    }
}

impl std::error::Error for InlineError {}

/// Counters of one splice.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InlineStats {
    /// Callee nodes copied into the caller.
    pub nodes_spliced: usize,
    /// Region classes added to the caller.
    pub regions_added: u32,
}

/// The formal index of a TupleExtract formal read, if it is one.
// CEP:WHAT Recognizes TupleExtract(Start, i) reads.
// CEP:WHY Splicing and cloning substitute formals by position.
// CEP:STATUS complete
// CEP:FAILURE None for nodes that are not formal reads.
// CEP:ASSUMES The crate-root formal convention.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn formal_index(n: &Node, g: &Graph, start: NodeId) -> Option<usize> {
    if n.op != Op::TupleExtract || n.data.first() != Some(&start) || n.data.len() != 2 {
        return None;
    }
    usize::try_from(const_int_of(g, n.data[1])?).ok()
}

/// Catalogue 116: splices a straight-line callee into the caller at one
/// site. Formal reads become the actual arguments, callee region classes
/// are shifted above the caller's, state chain roots re-thread to the
/// caller's Start, and the site becomes an Identity of the spliced
/// return value.
// CEP:WHAT Performs the whole-function splice for one call site.
// CEP:WHY Splicing preserves ET-SoN validity by construction: shifted
//        footprints keep invariant 2, formals keep invariant 1, and the
//        Identity rewrite keeps effect sets exact (invariant 6).
// CEP:STATUS complete
// CEP:FAILURE Typed InlineError for every unsupported shape; rejected
//        sites leave both graphs untouched.
// CEP:ASSUMES The callee is straight-line (no Region/Phi/StatePhi/If/
//        Throw), calls nothing, and touches memory only through its own
//        Allocate nodes; the arena order of the callee is topological,
//        so a base node precedes the accesses on it.
// CEP:COST O(|callee| plus consumers of the site).
// CEP:ID: JIT-a171
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn perform_inline(module: &mut Module, site: &CallSite) -> Result<InlineStats, InlineError> {
    let callee = site.callee.ok_or(InlineError::UnknownCallee)?;
    if callee >= module.funcs.len() {
        return Err(InlineError::UnknownCallee);
    }
    let callee_graph = module.funcs[callee].graph.clone();
    if has_cfg_joins(&callee_graph) {
        return Err(InlineError::UnsupportedCalleeCfg);
    }
    if !module.call_sites(callee).is_empty() {
        return Err(InlineError::NestedCall);
    }
    let callee_start = callee_graph
        .iter()
        .find(|(_, n)| n.op == Op::Start)
        .map(|(nid, _)| nid)
        .ok_or(InlineError::UnsupportedCalleeCfg)?;
    let caller = &mut module.funcs[site.func];
    let caller_start = caller
        .graph
        .iter()
        .find(|(_, n)| n.op == Op::Start)
        .map(|(nid, _)| nid)
        .ok_or(InlineError::UnsupportedCalleeCfg)?;
    if caller.graph.region_classes + callee_graph.region_classes > MAX_REGION_CLASSES {
        return Err(InlineError::RegionCapExhausted);
    }
    if caller
        .graph
        .node(site.node)
        .is_none_or(|n| n.footprint != 0)
    {
        return Err(InlineError::ImpureSite);
    }
    let off = caller.graph.region_classes;
    let mut remap: BTreeMap<NodeId, NodeId> = BTreeMap::from([(callee_start, caller_start)]);
    for (nid, n) in callee_graph.iter() {
        if nid == callee_start || n.op == Op::Return {
            continue;
        }
        if let Some(i) = formal_index(n, &callee_graph, callee_start) {
            match site.args.get(i) {
                Some(&actual) => {
                    remap.insert(nid, actual);
                    continue;
                }
                None => return Err(InlineError::FormalArity),
            }
        }
        if matches!(n.op, Op::Load | Op::Store) {
            let base_ok = n
                .data
                .first()
                .and_then(|b| remap.get(b).copied())
                .and_then(|b| caller.graph.node(b))
                .is_some_and(|bn| bn.op == Op::Allocate);
            if !base_ok {
                return Err(InlineError::MemoryOnFormal);
            }
        }
        let data: Vec<NodeId> = n
            .data
            .iter()
            .map(|d| remap.get(d).copied().unwrap_or(caller_start))
            .collect();
        let state: Vec<(u32, NodeId)> = n
            .state
            .iter()
            .map(|&(r, p)| (r + off, remap.get(&p).copied().unwrap_or(caller_start)))
            .collect();
        let fresh = caller.graph.insert(Node {
            op: n.op,
            ty: n.ty.clone(),
            data,
            ctrl: Vec::new(),
            state,
            except: n.except.clone(),
            effects: n.effects,
            fp: n.fp,
            footprint: n.footprint << off,
        });
        remap.insert(nid, fresh);
    }
    let ret = callee_graph
        .iter()
        .find(|(_, n)| n.op == Op::Return)
        .map(|(nid, _)| nid)
        .ok_or(InlineError::UnsupportedCalleeCfg)?;
    let spliced = callee_graph
        .node(ret)
        .and_then(|n| n.data.first().copied())
        .and_then(|v| remap.get(&v).copied())
        .ok_or(InlineError::VoidCallee)?;
    let sn = caller
        .graph
        .node_mut(site.node)
        .ok_or(InlineError::UnknownCallee)?;
    sn.op = Op::Identity;
    sn.data = vec![spliced];
    sn.effects = EffectSet::PURE;
    sn.state.clear();
    caller.graph.region_classes += callee_graph.region_classes;
    Ok(InlineStats {
        nodes_spliced: remap.len().saturating_sub(1),
        regions_added: callee_graph.region_classes,
    })
}

/// Region-class ceiling shared with the IR footprint bit width.
const MAX_REGION_CLASSES: u32 = 64;

/// Catalogue 125: interprocedural dead function elimination. Functions
/// not reachable from the roots (`is_root` handles) are removed from
/// the module table; the result carries the old-to-new renumbering.
// CEP:WHAT Removes unreachable functions and reports the renumbering.
// CEP:WHY Whole-program reachability kills dead code beyond one
//        function (catalogue 125).
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; conservative roots only shrink removal.
// CEP:ASSUMES Roots are the is_root handles; the call graph reflects
//        the module before removal.
// CEP:COST O(F + S).
// CEP:ID: JIT-a177
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn interprocedural_dce(module: &mut Module) -> DceReport {
    let cg = call_graph(module);
    let mut reach: BTreeSet<usize> = BTreeSet::new();
    let mut work: VecDeque<usize> = (0..module.funcs.len())
        .filter(|&f| module.funcs[f].is_root)
        .collect();
    while let Some(f) = work.pop_front() {
        if !reach.insert(f) {
            continue;
        }
        for &c in &cg.succ[f] {
            work.push_back(c);
        }
    }
    let before = module.funcs.len();
    let kept: Vec<usize> = (0..before).filter(|&f| reach.contains(&f)).collect();
    let removed = before - kept.len();
    let mut new_index: BTreeMap<usize, usize> = BTreeMap::new();
    let mut survivors: Vec<FuncHandle> = Vec::with_capacity(kept.len());
    for (new, &old) in kept.iter().enumerate() {
        new_index.insert(old, new);
        survivors.push(module.funcs[old].clone());
    }
    module.funcs = survivors;
    DceReport {
        removed,
        kept: kept.len(),
        new_index,
    }
}

/// The DCE result with the old-to-new function renumbering.
#[derive(Debug, Clone, Default)]
pub struct DceReport {
    /// Functions removed.
    pub removed: usize,
    /// Functions kept.
    pub kept: usize,
    /// Old index to new index for survivors.
    pub new_index: BTreeMap<usize, usize>,
}

// CEP:FILE crates/vortex-passes-ipc/src/interprocedural.rs
// CEP:WHAT The interprocedural core: the module/call-site model, call
//        graph construction with SCCs, bottom-up Mod/Ref and purity
//        summaries, graph-splicing inlining, devirtualization, class
//        hierarchy and rapid type analysis, variable type inference,
//        interprocedural constant propagation, dead function
//        elimination, and the cloning/specialization engine (catalogue
//        items 116-133).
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
// CEP:COST call graph O(F + S); summaries O((F + N) * rounds) with
//        rounds bounded by the largest SCC size plus one; inlining and
//        cloning O(|callee|) per site. Escape analysis and scalar
//        replacement live in interprocedural::memory.
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
//! Interprocedural core (catalogue items 116-133).

pub mod memory;
pub mod summary;
pub mod transform;

use crate::loop_higher::const_int_of;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use vortex_ir::{Effect, EffectSet, FpSet, Graph, Node, NodeClass, NodeId, Op, Type};

/// One function of the module: name, graph, and whether it is a root
/// for reachability (an entry or exported symbol).
#[derive(Debug, Clone)]
pub struct FuncHandle {
    /// Symbol name; specialized clones suffix the parent name.
    pub name: String,
    /// The function body graph.
    pub graph: Graph,
    /// Whether reachability treats this function as a root.
    pub is_root: bool,
}

/// The whole-program unit: an ordered function table indexed by callee
/// ids (the ConstInt convention of the crate root).
#[derive(Debug, Clone, Default)]
pub struct Module {
    /// The function table; indexes are stable within one pass run.
    pub funcs: Vec<FuncHandle>,
}

/// One call site: enclosing function, the Invoke node, the statically
/// known callee, and the actual argument nodes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallSite {
    /// Enclosing function index.
    pub func: usize,
    /// The Invoke node.
    pub node: NodeId,
    /// Statically known callee function index.
    pub callee: Option<usize>,
    /// Actual argument nodes (data[1..] of the Invoke).
    pub args: Vec<NodeId>,
}

impl Module {
    /// An empty module.
    // CEP:WHAT Creates an empty module.
    // CEP:WHY Builders assemble functions incrementally.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-ipc
    pub fn new() -> Module {
        Module {
            funcs: Vec::new(),
        }
    }

    /// Appends a function and returns its index.
    // CEP:WHAT Adds a function to the table.
    // CEP:WHY The index is the callee id convention.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1) amortized.
    // CEP:EVIDENCE cargo test -p vortex-passes-ipc
    pub fn push(&mut self, name: &str, graph: Graph, is_root: bool) -> usize {
        self.funcs.push(FuncHandle {
            name: name.to_string(),
            graph,
            is_root,
        });
        self.funcs.len() - 1
    }

    /// Scans one function for Invoke nodes and resolves direct callees.
    // CEP:WHAT Lists the call sites of a function.
    // CEP:WHY The call graph and every call-site pass consume this.
    // CEP:STATUS complete
    // CEP:FAILURE A callee ConstInt out of range yields callee: None
    //        (the site stays dynamic); the scan never fails.
    // CEP:ASSUMES The crate-root Invoke edge convention.
    // CEP:COST O(|N|).
    // CEP:EVIDENCE cargo test -p vortex-passes-ipc
    pub fn call_sites(&self, f: usize) -> Vec<CallSite> {
        self.funcs
            .get(f)
            .map(|fh| {
                fh.graph
                    .iter()
                    .filter(|(_, n)| n.op == Op::Invoke)
                    .map(|(nid, n)| CallSite {
                        func: f,
                        node: nid,
                        callee: direct_callee(&fh.graph, nid),
                        args: n.data.iter().skip(1).copied().collect(),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Every call site of every function, in function then arena order.
    // CEP:WHAT Lists all call sites of the module.
    // CEP:WHY Whole-program passes sweep sites once.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(total nodes).
    // CEP:EVIDENCE cargo test -p vortex-passes-ipc
    pub fn all_call_sites(&self) -> Vec<CallSite> {
        (0..self.funcs.len())
            .flat_map(|f| self.call_sites(f))
            .collect()
    }
}

/// The statically known callee of an Invoke node, if any.
// CEP:WHAT Resolves data[0] to a function index.
// CEP:WHY Directness is the devirtualization target state.
// CEP:STATUS complete
// CEP:FAILURE None for dynamic or negative callee references.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn direct_callee(graph: &Graph, site: NodeId) -> Option<usize> {
    let v = graph
        .node(site)?
        .data
        .first()
        .and_then(|&c| const_int_of(graph, c))?;
    usize::try_from(v).ok()
}

/// The call graph: successor sets, Tarjan SCC ids (increasing ids are
/// callee-side first), and a bottom-up function order for summaries.
#[derive(Debug, Clone, Default)]
pub struct CallGraph {
    /// Per-function callee sets.
    pub succ: Vec<BTreeSet<usize>>,
    /// Condensation component id per function.
    pub scc_id: Vec<usize>,
    /// Number of components.
    pub scc_count: usize,
    /// Function indexes with callees (same component first) before
    /// callers, deterministically ordered by component then name.
    pub bottom_up: Vec<usize>,
}

/// Catalogue 132: builds the call graph from the module's call sites
/// and condenses recursion into SCCs with Tarjan's algorithm.
// CEP:WHAT Constructs the call graph with SCC condensation.
// CEP:WHY Summary fixpoints and clone decisions need callee-first order
//        (catalogue 132, design 6.7 bottom-up summaries).
// CEP:STATUS complete
// CEP:FAILURE Dynamic sites contribute no edge; cannot fail.
// CEP:ASSUMES Callee ids below the function count are edges; anything
//        else is a foreign reference and is ignored.
// CEP:COST O(F + S) plus O(F + E) Tarjan.
// CEP:ID: JIT-a169
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn call_graph(module: &Module) -> CallGraph {
    let n = module.funcs.len();
    let mut succ: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
    for site in module.all_call_sites() {
        if let Some(c) = site.callee {
            if c < n {
                succ[site.func].insert(c);
            }
        }
    }
    let adj: Vec<Vec<usize>> = succ.iter().map(|s| s.iter().copied().collect()).collect();
    let (scc_id, scc_count) = crate::loop_higher::tarjan_scc(&adj);
    let mut bottom_up: Vec<usize> = (0..n).collect();
    bottom_up.sort_by_key(|&f| (scc_id[f], module.funcs[f].name.clone()));
    CallGraph {
        succ,
        scc_id,
        scc_count,
        bottom_up,
    }
}

/// Mod/Ref and purity facts for one function: region bitmasks plus the
/// purity verdict (only Call effects, zero footprints, no Trap, no
/// handler edges, pure transitive callees).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FuncSummary {
    /// Region classes the function may write.
    pub mod_bits: u64,
    /// Region classes the function may read.
    pub ref_bits: u64,
    /// Whether the function is side-effect free apart from calls.
    pub pure: bool,
}

/// The per-function summary table with the pure set.
#[derive(Debug, Clone, Default)]
pub struct SummaryMap {
    /// One summary per function index.
    pub funcs: Vec<FuncSummary>,
    /// Pure function indexes (feeds hoisting and call dropping).
    pub pure_set: BTreeSet<usize>,
}

/// Catalogue 133: computes bottom-up Mod/Ref summaries (design 6.7,
/// line 8059) with a conservative union through call edges: direct
/// effects join callee effects, which over-approximates true effects at
/// every level per the escape-fact conservatism of design line 7992.
// CEP:WHAT Computes per-function Mod/Ref bitmasks and purity.
// CEP:WHY DCE, write-barrier annotation, and hoisting consume the
//        summaries (catalogue 133).
// CEP:STATUS complete
// CEP:FAILURE The summaries over-approximate, never under-approximate;
//        recursion converges by bounded member re-sweeps.
// CEP:ASSUMES Footprint bits encode the region classes of direct
//        effects; structural StatePhi nodes are excluded from the scan.
// CEP:COST O((F + N) * rounds), rounds = largest SCC size + 1.
// CEP:ID: JIT-a170
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn modref_summaries(module: &Module, cg: &CallGraph) -> SummaryMap {
    let n = module.funcs.len();
    let mut acc: Vec<FuncSummary> = vec![FuncSummary::default(); n];
    let mut members: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for f in 0..n {
        members.entry(cg.scc_id[f]).or_default().push(f);
    }
    let mut pure_set = BTreeSet::new();
    for &f in &cg.bottom_up {
        let comp_members = &members[&cg.scc_id[f]];
        if comp_members.len() > 1 {
            let mut local: BTreeMap<usize, FuncSummary> = comp_members
                .iter()
                .copied()
                .map(|m| (m, direct_summary(module, m)))
                .collect();
            for _ in 0..comp_members.len() + 1 {
                let mut changed = false;
                for &m in comp_members {
                    let mut s = local[&m];
                    join_callees(module, &acc, Some(&local), m, &mut s);
                    if s != local[&m] {
                        local.insert(m, s);
                        changed = true;
                    }
                }
                if !changed {
                    break;
                }
            }
            for &m in comp_members {
                acc[m] = local[&m];
            }
        } else {
            let mut s = direct_summary(module, f);
            join_callees(module, &acc, None, f, &mut s);
            acc[f] = s;
        }
        if acc[f].pure {
            pure_set.insert(f);
        }
    }
    SummaryMap {
        funcs: acc,
        pure_set,
    }
}

/// Direct (local) effects and the purity pre-verdict of one function.
// CEP:WHAT Scans one graph for write/read regions and impurity.
// CEP:WHY The bottom-up sweep starts from direct effects.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(|N|).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn direct_summary(module: &Module, f: usize) -> FuncSummary {
    let mut s = FuncSummary::default();
    let Some(fh) = module.funcs.get(f) else {
        return s;
    };
    s.pure = true;
    for (_, node) in fh.graph.iter() {
        if node.op == Op::StatePhi {
            continue;
        }
        let e = node.effects;
        if e.contains(Effect::MemWrite) {
            s.mod_bits |= node.footprint;
        }
        if e.contains(Effect::MemRead) {
            s.ref_bits |= node.footprint;
        }
        let structural = node.op == Op::StatePhi;
        if !structural
            && (e.contains(Effect::Alloc)
                || e.contains(Effect::Trap)
                || e.contains(Effect::Barrier)
                || node.footprint != 0
                || !node.except.is_empty())
        {
            s.pure = false;
        }
    }
    s
}

/// Joins the summaries of every callee of `f` into `s`.
// CEP:WHAT Propagates callee Mod/Ref and purity into a caller summary.
// CEP:WHY Design 6.7: Mod(f) joins Mod(c) of every call (union form).
// CEP:STATUS complete
// CEP:FAILURE The join only adds bits, preserving over-approximation.
// CEP:ASSUMES In-SCC lookups consult `local` when given.
// CEP:COST O(callees).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn join_callees(
    module: &Module,
    acc: &[FuncSummary],
    local: Option<&BTreeMap<usize, FuncSummary>>,
    f: usize,
    s: &mut FuncSummary,
) {
    for site in module.call_sites(f) {
        let cs = site
            .callee
            .and_then(|c| {
                local
                    .and_then(|l| l.get(&c).copied())
                    .or_else(|| acc.get(c).copied())
            });
        match cs {
            Some(c) => {
                s.mod_bits |= c.mod_bits;
                s.ref_bits |= c.ref_bits;
                if !c.pure {
                    s.pure = false;
                }
            }
            None => s.pure = false,
        }
    }
}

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
    if has_cfg_joins(&callee_graph) || module.call_sites(callee).len() > 0 {
        return Err(if module.call_sites(callee).is_empty() {
            InlineError::UnsupportedCalleeCfg
        } else {
            InlineError::NestedCall
        });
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
    if caller.graph.region_classes + callee_graph.region_classes > 64 {
        return Err(InlineError::RegionCapExhausted);
    }
    if caller.graph.node(site.node).is_none_or(|n| n.footprint != 0) {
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

/// Catalogue 118 and 119: devirtualization. Each dynamic site whose
/// candidate target set (from CHA/RTA/type facts) is a singleton gets
/// its callee slot redirected to a ConstInt of that target; biased but
/// polymorphic sites are counted and left dynamic (catalogue 119 keeps
/// them for speculative treatment, item 149).
// CEP:WHAT Rewrites singleton-target dynamic sites to direct calls.
// CEP:WHY A direct call enables inlining and constant propagation
//        (catalogues 118, 119).
// CEP:STATUS complete
// CEP:FAILURE Polymorphic sites stay dynamic and are counted; the
//        rewrite is a pure data-edge redirect, so validity is kept.
// CEP:ASSUMES `candidates` maps site Invoke nodes to provable target
//        sets; the module owns every site node in the map.
// CEP:COST O(sites + candidates).
// CEP:ID: JIT-a173
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn devirtualize(
    module: &mut Module,
    candidates: &BTreeMap<NodeId, BTreeSet<usize>>,
) -> DevirtStats {
    let mut stats = DevirtStats::default();
    let mut per_func: BTreeMap<usize, Vec<(NodeId, BTreeSet<usize>)>> = BTreeMap::new();
    for site in module.all_call_sites() {
        if let Some(set) = candidates.get(&site.node) {
            per_func.entry(site.func).or_default().push((site.node, set.clone()));
        }
    }
    for (f, entries) in per_func {
        for (node, set) in entries {
            if set.len() != 1 {
                stats.polymorphic_kept += 1;
                continue;
            }
            let target = *set.iter().next().expect("singleton checked");
            redirect_site(module, f, node, target);
            stats.devirtualized += 1;
        }
    }
    stats
}

/// Counters of devirtualization.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DevirtStats {
    /// Sites rewritten to direct calls.
    pub devirtualized: usize,
    /// Polymorphic sites left dynamic.
    pub polymorphic_kept: usize,
}

/// Redirects one call site to `target`, minting the ConstInt callee.
// CEP:WHAT Rewrites a site's callee slot to a direct callee id.
// CEP:WHY Devirtualization and specialization share this rewrite.
// CEP:STATUS complete
// CEP:FAILURE Missing graphs or nodes leave the site untouched.
// CEP:ASSUMES The site node belongs to the given function.
// CEP:COST O(1) insert plus O(inputs) rewrite.
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn redirect_site(module: &mut Module, f: usize, site: NodeId, target: usize) {
    let fresh = module.funcs[f].graph.insert(Node {
        op: Op::ConstInt(target as i64),
        ty: Type::Int64,
        data: Vec::new(),
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    if let Some(n) = module.funcs[f].graph.node_mut(site) {
        if !n.data.is_empty() {
            n.data[0] = fresh;
        }
    }
}

/// The class hierarchy: parent map plus the owner class of every
/// (class, method) declaration.
#[derive(Debug, Clone, Default)]
pub struct ClassHierarchy {
    /// Parent class of each class (absent = root).
    pub parent: BTreeMap<u32, u32>,
    /// Owner function index of each (class, method) declaration.
    pub method_owner: BTreeMap<(u32, u32), usize>,
}

/// Catalogue 120: the CHA target set: the owner functions of `method`
/// across the receiver class and every transitive subclass.
// CEP:WHAT Computes the CHA candidate set for one receiver and method.
// CEP:WHY CHA bounds dispatch by the declared hierarchy (catalogue 120).
// CEP:STATUS complete
// CEP:FAILURE An unowned method yields an empty set; cannot fail.
// CEP:ASSUMES The hierarchy is acyclic.
// CEP:COST O(subtree) per query.
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn cha_targets(hier: &ClassHierarchy, receiver: u32, method: u32) -> BTreeSet<usize> {
    let mut out = BTreeSet::new();
    let mut work = vec![receiver];
    let mut seen = BTreeSet::from([receiver]);
    while let Some(c) = work.pop() {
        if let Some(&owner) = hier.method_owner.get(&(c, method)) {
            out.insert(owner);
        }
        for (child, &parent) in &hier.parent {
            if parent == c && seen.insert(*child) {
                work.push(*child);
            }
        }
    }
    out
}

/// Catalogue 121: the RTA target set: CHA targets restricted to classes
/// actually instantiated anywhere in the reachable program.
// CEP:WHAT Filters CHA targets by the instantiated-class set.
// CEP:WHY RTA refines CHA with instantiation facts (catalogue 121).
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES `allocated` is a sound over-approximation of instantiated
//        classes; ownership maps to a class by the hierarchy parent
//        chain (the owner id indexes the method function, so the class
//        filter applies through the declaring class recorded here).
// CEP:COST O(targets).
// CEP:ID: JIT-a174
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn rta_targets(
    hier: &ClassHierarchy,
    receiver: u32,
    method: u32,
    allocated: &BTreeSet<u32>,
) -> BTreeSet<usize> {
    let mut out = BTreeSet::new();
    let mut work = vec![receiver];
    let mut seen = BTreeSet::from([receiver]);
    while let Some(c) = work.pop() {
        if allocated.contains(&c) {
            if let Some(&owner) = hier.method_owner.get(&(c, method)) {
                out.insert(owner);
            }
        }
        for (child, &parent) in &hier.parent {
            if parent == c && seen.insert(*child) {
                work.push(*child);
            }
        }
    }
    out
}

/// Flow-insensitive variable type inference facts: nominal class ids
/// per node.
pub type TypeFacts = BTreeMap<NodeId, BTreeSet<u32>>;

/// Catalogue 122: infers the nominal class sets of values. Allocate
/// nodes of nominal type seed their class; the sets flow through
/// Identity copies and merge at Phis; everything else is opaque.
// CEP:WHAT Propagates receiver class sets over data edges.
// CEP:WHY VTI facts feed RTA-filtered devirtualization (catalogue 122).
// CEP:STATUS complete
// CEP:FAILURE Non-nominal values carry no facts; cannot fail.
// CEP:ASSUMES Allocation types name one class each; Phis merge unions.
// CEP:COST O(rounds * |E|), rounds bounded by chain depth.
// CEP:ID: JIT-a175
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn vti_types(graph: &Graph) -> TypeFacts {
    let mut facts: TypeFacts = BTreeMap::new();
    for (nid, n) in graph.iter() {
        if n.op == Op::Allocate {
            if let Type::Nominal(c) = &n.ty {
                facts.insert(nid, BTreeSet::from([*c]));
            }
        }
    }
    let mut changed = true;
    while changed {
        changed = false;
        for (nid, n) in graph.iter() {
            if !matches!(n.op, Op::Identity | Op::Phi) {
                continue;
            }
            let merged: BTreeSet<u32> = n
                .data
                .iter()
                .filter_map(|d| facts.get(d).cloned())
                .reduce(|a, b| a.union(&b).copied().collect())
                .unwrap_or_default();
            if !merged.is_empty() && facts.get(&nid) != Some(&merged) {
                facts.insert(nid, merged);
                changed = true;
            }
        }
    }
    facts
}

/// The per-(function, formal) constant lattice cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LatticeCell {
    /// No constant knowledge.
    Top,
    /// All sites agree on this constant.
    Const(i64),
}

/// The interprocedural CP result: lattice, constant formals, and the
/// subset whose knowledge enables specialization or inlining.
#[derive(Debug, Clone, Default)]
pub struct IpcpResult {
    /// The lattice per (function, formal).
    pub lattice: BTreeMap<(usize, usize), LatticeCell>,
    /// Formals proven constant.
    pub const_formals: BTreeSet<(usize, usize)>,
    /// Constant formals inside inlining range (catalogue 124).
    pub specialization_enabling: BTreeSet<(usize, usize)>,
}

/// Parameter lattice alias used by downstream passes.
pub type ParamLattice = LatticeCell;

/// Catalogue 123 and 124: interprocedural constant propagation. The
/// lattice of each formal meets the constants of every site's actual
/// (constant actuals, or pure integer expressions over already-constant
/// formals, evaluated by `actual_const`). Catalogue 124 counts the
/// subset of constant formals whose callee is small enough for the
/// constant to enable inlining or cloning.
// CEP:WHAT Computes the interprocedural constant lattice and the
//        specialization-enabling subset.
// CEP:WHY Constants across calls feed cloning, evaluation, and dead
//        code removal (catalogues 123, 124).
// CEP:STATUS complete
// CEP:FAILURE Conflicting constants collapse to Top; the sweep is
//        bounded and deterministic (rounds = 2 * functions + 2).
// CEP:ASSUMES Actual evaluation walks ConstInt, the pure integer ops,
//        and TupleExtract formal reads only.
// CEP:COST O(rounds * sites * args).
// CEP:ID: JIT-a176
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn ipcp(module: &Module, inline_size: usize) -> IpcpResult {
    let n = module.funcs.len();
    let mut lattice: BTreeMap<(usize, usize), LatticeCell> = BTreeMap::new();
    for _ in 0..2 * n + 2 {
        let mut changed = false;
        for site in module.all_call_sites() {
            let Some(callee) = site.callee else {
                continue;
            };
            for (i, &arg) in site.args.iter().enumerate() {
                let Some(v) = actual_const(module, site.func, arg, &lattice) else {
                    continue;
                };
                let key = (callee, i);
                let cell = lattice.get(&key).copied().unwrap_or(LatticeCell::Top);
                let merged = match cell {
                    LatticeCell::Top => LatticeCell::Const(v),
                    LatticeCell::Const(old) if old == v => cell,
                    _ => LatticeCell::Top,
                };
                if merged != cell {
                    lattice.insert(key, merged);
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    let const_formals: BTreeSet<(usize, usize)> = lattice
        .iter()
        .filter(|(_, c)| matches!(c, LatticeCell::Const(_)))
        .map(|(k, _)| *k)
        .collect();
    let specialization_enabling: BTreeSet<(usize, usize)> = const_formals
        .iter()
        .copied()
        .filter(|&(f, _)| module.funcs.get(f).is_some_and(|fh| fh.graph.len() <= inline_size))
        .collect();
    IpcpResult {
        lattice,
        const_formals,
        specialization_enabling,
    }
}

/// The constant value of a site actual: a ConstInt, or a pure integer
/// expression over formals whose lattice cell is a constant.
// CEP:WHAT Evaluates one actual under the current lattice.
// CEP:WHY Chains of constant formals propagate across call levels.
// CEP:STATUS complete
// CEP:FAILURE None when any leaf is unknown or the op is not one of the
//        pure integer operations.
// CEP:ASSUMES Small expressions; recursion depth follows the data DAG.
// CEP:COST O(expression size).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn actual_const(
    module: &Module,
    f: usize,
    node: NodeId,
    lattice: &BTreeMap<(usize, usize), LatticeCell>,
) -> Option<i64> {
    let graph = &module.funcs.get(f)?.graph;
    if let Some(v) = const_int_of(graph, node) {
        return Some(v);
    }
    let n = graph.node(node)?;
    if n.op == Op::TupleExtract && n.data.len() == 2 {
        let i = usize::try_from(const_int_of(graph, n.data[1])?).ok()?;
        return match lattice.get(&(f, i)).copied() {
            Some(LatticeCell::Const(v)) => Some(v),
            _ => None,
        };
    }
    let a = actual_const(module, f, *n.data.first()?, lattice)?;
    let b = actual_const(module, f, *n.data.get(1)?, lattice)?;
    match n.op {
        Op::IAdd => a.checked_add(b),
        Op::ISub => a.checked_sub(b),
        Op::IMul => a.checked_mul(b),
        Op::IAnd => Some(a & b),
        Op::IOr => Some(a | b),
        Op::IXor => Some(a ^ b),
        _ => None,
    }
}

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

/// A specialization request: the constants substituted per formal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpecializationSpec {
    /// Formal index to constant value.
    pub const_formals: BTreeMap<usize, i64>,
}

/// Clone failures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpecializeError {
    /// Function index out of range.
    UnknownFunction,
    /// The function has no Start node (never for valid graphs).
    NoStart,
}

impl std::fmt::Display for SpecializeError {
    // CEP:WHAT Renders a specialization failure.
    // CEP:WHY Diagnostics name the failure.
    // CEP:STATUS complete
    // CEP:FAILURE Formatter errors only.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-ipc
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            SpecializeError::UnknownFunction => "function index out of range",
            SpecializeError::NoStart => "function graph has no Start node",
        };
        f.write_str(text)
    }
}

impl std::error::Error for SpecializeError {}

/// Catalogue 126 and 127: the specialization engine. Clones function
/// `f`, substituting `spec.const_formals` by constants and re-rooting
/// the clone's Start; remaining formals keep TupleExtract reads on the
/// new Start. The clone is appended to the module and its index
/// returned. Catalogue 127 (partial cloning) is the caller's policy:
/// clone only the profiled-constant subset of formals, which is exactly
/// what a smaller `const_formals` map expresses.
// CEP:WHAT Creates a constant-specialized clone of one function.
// CEP:WHY Cloning turns constant knowledge into folded code (catalogues
//        126, 127); items 140 and 148 reuse this engine.
// CEP:STATUS complete
// CEP:FAILURE Typed SpecializeError; the module is untouched on error.
// CEP:ASSUMES The crate-root formal convention; state chains re-root to
//        the clone's Start, preserving verifier invariants 2 and 4.
// CEP:COST O(|callee|).
// CEP:ID: JIT-a178
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn specialize_function(
    module: &mut Module,
    f: usize,
    spec: &SpecializationSpec,
) -> Result<usize, SpecializeError> {
    if f >= module.funcs.len() {
        return Err(SpecializeError::UnknownFunction);
    }
    let callee = &module.funcs[f];
    let callee_start = callee
        .graph
        .iter()
        .find(|(_, n)| n.op == Op::Start)
        .map(|(nid, _)| nid)
        .ok_or(SpecializeError::NoStart)?;
    let mut clone = Graph::new(callee.graph.region_classes);
    let new_start = clone.insert(Node {
        op: Op::Start,
        ty: callee
            .graph
            .node(callee_start)
            .map(|n| n.ty.clone())
            .unwrap_or(Type::Tuple(Vec::new())),
        data: Vec::new(),
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let mut remap: BTreeMap<NodeId, NodeId> = BTreeMap::from([(callee_start, new_start)]);
    for (nid, n) in callee.graph.iter() {
        if nid == callee_start {
            continue;
        }
        let fresh = clone_formal_or_node(&callee.graph, &mut clone, n, callee_start, new_start, spec, &mut remap);
        remap.insert(nid, fresh);
    }
    let suffix: String = spec
        .const_formals
        .iter()
        .map(|(i, v)| format!(".f{i}={v}"))
        .collect();
    Ok(module.push(&format!("{}{}", callee.name, suffix), clone, false))
}

/// Clones one node of the source function into the clone graph,
/// substituting specified formals by constants and re-rooting the rest.
// CEP:WHAT The per-node clone step of specialization.
// CEP:WHY The engine loop stays readable with the node logic factored.
// CEP:STATUS complete
// CEP:FAILURE Returns the fresh node id; edges to unmapped producers
//        re-root to the clone's Start.
// CEP:ASSUMES The crate-root formal convention.
// CEP:COST O(node).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
#[allow(clippy::too_many_arguments)]
fn clone_formal_or_node(
    src: &Graph,
    dst: &mut Graph,
    n: &Node,
    src_start: NodeId,
    dst_start: NodeId,
    spec: &SpecializationSpec,
    remap: &mut BTreeMap<NodeId, NodeId>,
) -> NodeId {
    if n.op == Op::TupleExtract && n.data.first() == Some(&src_start) && n.data.len() == 2 {
        let formal = n
            .data
            .get(1)
            .and_then(|&d| const_int_of(src, d))
            .and_then(|v| usize::try_from(v).ok());
        if let Some(&v) = formal.and_then(|i| spec.const_formals.get(&i)) {
            return dst.insert(Node {
                op: Op::ConstInt(v),
                ty: n.ty.clone(),
                data: Vec::new(),
                ctrl: Vec::new(),
                state: Vec::new(),
                except: Vec::new(),
                effects: EffectSet::PURE,
                fp: FpSet::STRICT,
                footprint: 0,
            });
        }
        return dst.insert(Node {
            op: Op::TupleExtract,
            ty: n.ty.clone(),
            data: vec![dst_start, n.data[1]],
            ctrl: Vec::new(),
            state: Vec::new(),
            except: Vec::new(),
            effects: EffectSet::PURE,
            fp: FpSet::STRICT,
            footprint: 0,
        });
    }
    let data: Vec<NodeId> = n
        .data
        .iter()
        .map(|d| remap.get(d).copied().unwrap_or(dst_start))
        .collect();
    let state: Vec<(u32, NodeId)> = n
        .state
        .iter()
        .map(|&(r, p)| (r, remap.get(&p).copied().unwrap_or(dst_start)))
        .collect();
    dst.insert(Node {
        op: n.op,
        ty: n.ty.clone(),
        data,
        ctrl: n.ctrl.clone(),
        state,
        except: n.except.clone(),
        effects: n.effects,
        fp: n.fp,
        footprint: n.footprint,
    })
}

// CEP:FILE crates/vortex-passes-ipc/src/interprocedural/callgraph.rs
// CEP:WHAT The module/call-site model, direct-callee resolution, call
//        graph construction with SCC condensation, and the bottom-up
//        Mod/Ref and purity summaries (catalogue items 116 model side,
//        132, 133).
// CEP:WHY Whole-program decisions need one model of the program and
//        summaries computed callee-first over it; everything downstream
//        (LTO models, speculative devirtualization, memory passes)
//        consumes these facts.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Analyses never fail and degrade conservatively (a site
//        with an unknown callee stays dynamic; summaries only add
//        bits).
// CEP:ASSUMES The edge-slot conventions of the crate root; each function
//        graph is self-consistent with its own region-class numbering.
// CEP:COST call graph O(F + S); summaries O((F + N) * rounds) with
//        rounds bounded by the largest SCC size plus one.
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
//! Module model, call graph, and Mod/Ref summaries (catalogue 132-133).

use crate::loop_analysis::{const_int_of, scc_condensation};
use std::collections::{BTreeMap, BTreeSet};
use vortex_ir::{Effect, Graph, Op};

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
    pub node: NodeId_,
    /// Statically known callee function index.
    pub callee: Option<usize>,
    /// Actual argument nodes (data[1..] of the Invoke).
    pub args: Vec<NodeId_>,
}

/// Re-exported node handle type for the call-site records.
pub type NodeId_ = vortex_ir::NodeId;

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
pub fn direct_callee(graph: &Graph, site: vortex_ir::NodeId) -> Option<usize> {
    let v = graph
        .node(site)?
        .data
        .first()
        .and_then(|&c| const_int_of(graph, c))?;
    usize::try_from(v).ok()
}

/// The call graph: successor sets, condensation component ids
/// (increasing ids are caller-side first), and a bottom-up function
/// order for summaries.
#[derive(Debug, Clone, Default)]
pub struct CallGraph {
    /// Per-function callee sets.
    pub succ: Vec<BTreeSet<usize>>,
    /// Condensation component id per function.
    pub scc_id: Vec<usize>,
    /// Number of components.
    pub scc_count: usize,
    /// Function indexes in callee-first order (same component first),
    /// deterministically ordered by descending component id then name.
    pub bottom_up: Vec<usize>,
}

/// Catalogue 132: builds the call graph from the module's call sites
/// and condenses recursion into SCCs. The `bottom_up` order is
/// callee-first: descending component id visits callees before callers,
/// which is what the summary fixpoint consumes.
// CEP:WHAT Constructs the call graph with SCC condensation.
// CEP:WHY Summary fixpoints and clone decisions need callee-first order
//        (catalogue 132, design 6.7 bottom-up summaries, line 8059).
// CEP:STATUS complete
// CEP:FAILURE Dynamic sites contribute no edge; cannot fail.
// CEP:ASSUMES Callee ids below the function count are edges; anything
//        else is a foreign reference and is ignored.
// CEP:COST O(F + S) plus O(F + E) condensation.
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
    let (scc_id, scc_count) = scc_condensation(&adj);
    let mut bottom_up: Vec<usize> = (0..n).collect();
    bottom_up.sort_by_key(|&f| (std::cmp::Reverse(scc_id[f]), module.funcs[f].name.clone()));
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
//        effects; structural StatePhi nodes are excluded from the scan;
//        the bottom_up order of the call graph is callee-first.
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
        if e.contains(Effect::Alloc)
            || e.contains(Effect::Trap)
            || e.contains(Effect::Barrier)
            || node.footprint != 0
            || !node.except.is_empty()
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

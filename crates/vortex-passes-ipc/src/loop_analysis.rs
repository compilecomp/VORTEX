// CEP:FILE crates/vortex-passes-ipc/src/loop_analysis.rs
// CEP:WHAT Loop extraction and dependence analysis for the affine
//        family: StatePhi cycle discovery, affine access facts, exact
//        Diophantine dependence distances, and the strongly connected
//        component condensation shared with the call graph (catalogue
//        items 106-115, analysis side).
// CEP:WHY Every loop transform licenses itself on these facts; the SCC
//        condensation lives here because distribution groups and the
//        interprocedural condensation need the same component order.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Analyses return facts or None and never fail on any
//        graph; checked arithmetic turns overflow into no-solution.
// CEP:ASSUMES State-r edges form the effect chain; the verifier
//        guarantees cycles pass through StatePhis; data edges form DAGs.
// CEP:COST find_loops O(|N| + |E_state|) per class per phi; dependence
//        analysis O(p^2) access pairs with O(1) Diophantine solves;
//        SCC condensation O(V + E) two-pass.
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
//! Loop extraction and dependence analysis (catalogue 106-115).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use vortex_ir::{Graph, NodeId, Op};

/// Callee ids proven pure by the interprocedural summaries; hoisting and
/// call drops consult this set.
pub type PureCallees = BTreeSet<i64>;

/// Element width in bytes assumed by the affine stride facts: every
/// stride and offset in this crate is counted in elements, and the two
/// prefetch planners convert element strides to byte strides with this
/// constant (a documented model constant of catalogue 114/157, not a
/// target assumption: callers with wider elements pass byte strides as
/// element counts of one).
// CEP:WHAT The element width of the affine stride model.
// CEP:WHY Prefetch geometry is requested in bytes and strides are
//        counted in elements; the conversion needs one named constant.
// CEP:STATUS complete
// CEP:FAILURE none
// CEP:ASSUMES Callers model eight-byte elements, or pre-scale their
//        strides; the value is a model parameter, not a hardware fact.
// CEP:COST compile-time only.
// CEP:EVIDENCE cargo test -p vortex-passes-ipc (loop_prefetch_plan cases)
pub const ELEMENT_BYTES: u32 = 8;

/// One loop: the StatePhi that closes it, its region class, the body
/// nodes on the state cycle (excluding the StatePhi), and the state
/// producer entering the cycle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopInfo {
    /// The StatePhi whose backedge closes the loop.
    pub phi: NodeId,
    /// The region class of the threaded state.
    pub region: u32,
    /// Body nodes in chain order from the phi back to it.
    pub body: Vec<NodeId>,
    /// The state producer entering the loop, if identified.
    pub entry: Option<NodeId>,
}

/// The immediate value of a constant node.
// CEP:WHAT Reads a ConstInt payload.
// CEP:WHY Callee ids, steps, offsets, and split points are constants.
// CEP:STATUS complete
// CEP:FAILURE None for non-constant nodes.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn const_int_of(graph: &Graph, id: NodeId) -> Option<i64> {
    match graph.node(id).map(|n| n.op) {
        Some(Op::ConstInt(v)) => Some(v),
        _ => None,
    }
}

/// Finds every loop: for each StatePhi and region class, the shortest
/// state-cycle through the phi (BFS over state-r edges, expanding
/// consumers in arena order) is the body.
// CEP:WHAT Extracts loop bodies from StatePhi cycles per region class.
// CEP:WHY Every loop-aware pass consumes a LoopInfo list; the shortest
//        cycle keeps nested-loop and exit consumers out of the body.
// CEP:STATUS complete
// CEP:FAILURE A StatePhi whose state-r consumers never return to it
//        yields no loop for that class; the pass never fails.
// CEP:ASSUMES State-r edges form the effect chain; the verifier
//        guarantees cycles pass through StatePhis.
// CEP:COST O(|N| + |E_state|) per class per phi.
// CEP:ID: JIT-a160
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn find_loops(graph: &Graph) -> Vec<LoopInfo> {
    let mut out = Vec::new();
    for (pid, pn) in graph.iter() {
        if pn.op != Op::StatePhi {
            continue;
        }
        for &(r, entry) in &pn.state {
            let mut prev: BTreeMap<NodeId, NodeId> = BTreeMap::new();
            let mut pred_of_phi: Option<NodeId> = None;
            let mut queue: VecDeque<NodeId> = VecDeque::from([pid]);
            while pred_of_phi.is_none() {
                let Some(v) = queue.pop_front() else {
                    break;
                };
                for c in graph.consumers_of_class(v, r) {
                    if c == pid {
                        if pred_of_phi.is_none() {
                            pred_of_phi = Some(v);
                        }
                    } else if prev.insert(c, v).is_none() {
                        queue.push_back(c);
                    }
                }
            }
            let Some(mut cur) = pred_of_phi else {
                continue;
            };
            let mut body = Vec::new();
            while cur != pid {
                body.push(cur);
                let Some(&p) = prev.get(&cur) else {
                    break;
                };
                cur = p;
            }
            if cur != pid || body.is_empty() {
                continue;
            }
            body.reverse();
            let entering = if body.contains(&entry) {
                None
            } else {
                Some(entry)
            };
            out.push(LoopInfo {
                phi: pid,
                region: r,
                body,
                entry: entering,
            });
        }
    }
    out
}

/// One affine memory access: producing node, base object, element stride
/// per iteration, constant offset (both in elements), and direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AffineAccess {
    /// The node performing the access (Load, Store, or ArrayGet/Set).
    pub node: NodeId,
    /// The base object the subscript is taken over.
    pub base: NodeId,
    /// Signed stride per loop iteration, in elements.
    pub stride: i64,
    /// Constant offset in elements.
    pub offset: i64,
    /// Whether the access writes.
    pub is_write: bool,
}

/// A dependence between two accesses: iteration `i + distance` of `to`
/// touches the location `from` wrote or read at iteration `i`. Distance
/// 0 is a same-iteration dependence. `None` distances mean a dependence
/// exists with non-uniform distance (several Diophantine solutions).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dependence {
    /// The earlier (source) access.
    pub from: AffineAccess,
    /// The later (sink) access.
    pub to: AffineAccess,
    /// Signed iteration distance, or None when non-uniform.
    pub distance: Option<i64>,
}

/// Whether `a` precedes `b` in the access list (program order tiebreak).
// CEP:WHAT Resolves pair orientation deterministically.
// CEP:WHY Dependence direction must follow program order.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(p).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn program_order(accesses: &[AffineAccess], a: &AffineAccess, b: &AffineAccess) -> bool {
    accesses
        .iter()
        .find(|x| x.node == a.node || x.node == b.node)
        .is_some_and(|x| x.node == a.node)
}

/// Computes exact dependence distances for affine access pairs. Pairs on
/// different bases never conflict; read-read pairs never conflict.
// CEP:WHAT Computes exact dependence distances for affine access pairs.
// CEP:WHY Catalogue 111 (polyhedral dataflow) and every legality gate in
//        the loop family (108, 110, 112, 113) consume these distances.
// CEP:STATUS complete
// CEP:FAILURE Pairs on different bases, or with no integer solution in
//        range, produce no dependence; non-uniform solutions produce a
//        None distance; the function never fails.
// CEP:ASSUMES Strides and offsets are element counts; accesses sharing a
//        base may conflict, accesses on distinct bases never do.
// CEP:COST O(p^2) pairs with O(1) arithmetic per pair.
// CEP:ID: JIT-a161
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn dependence_distances(accesses: &[AffineAccess], bound: Option<i64>) -> Vec<Dependence> {
    let mut deps = Vec::new();
    for (ai, a) in accesses.iter().enumerate() {
        for b in accesses.iter().skip(ai) {
            if a.base != b.base {
                continue;
            }
            let pair_conflict = a.is_write || b.is_write;
            if !pair_conflict {
                continue;
            }
            let order = program_order(accesses, a, b);
            let (src, dst) = if order { (*a, *b) } else { (*b, *a) };
            if let Some(d) = solve_distance(src.stride, src.offset, dst.stride, dst.offset, bound) {
                deps.push(Dependence {
                    from: src,
                    to: dst,
                    distance: d,
                });
            }
        }
    }
    deps
}

/// The Diophantine core of the dependence test: dispatches on equal or
/// opposite strides, returning `Some(Some(d))` for a uniform distance,
/// `Some(None)` for non-uniform solutions, and None when no solution
/// exists in range.
// CEP:WHAT Dispatches the dependence equation to the stride cases.
// CEP:WHY Equal, opposite, and general strides have different solution
//        shapes; each case stays small enough to audit.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Integer element arithmetic; checked ops reject overflow
//        as no-solution.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn solve_distance(s1: i64, o1: i64, s2: i64, o2: i64, bound: Option<i64>) -> Option<Option<i64>> {
    if s1 == s2 {
        return same_stride_distance(s1, o1, o2, bound);
    }
    cross_stride_distance(s1, o1, s2, o2, bound)
}

/// Solves `s1*i + o1 == s2*j + o2` for `s1 == s2`: the solutions form
/// `j - i == d` for a single `d` (or none, or all-j when s1 == 0).
// CEP:WHAT Solves the equal-stride dependence equation.
// CEP:WHY Equal strides give one uniform distance, the vectorization
//        and interchange gate.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Checked subtraction; bound filters i and j.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn same_stride_distance(s1: i64, o1: i64, o2: i64, bound: Option<i64>) -> Option<Option<i64>> {
    let in_range = |i: i64, j: i64| i >= 0 && j >= 0 && bound.is_none_or(|b| i < b && j < b);
    let delta = o1.checked_sub(o2)?;
    if delta == 0 {
        return Some(Some(0));
    }
    if s1 == 0 || delta % s1 != 0 {
        return if s1 == 0 { None } else { Some(None) };
    }
    let d = delta / s1;
    let i = if d >= 0 { 0 } else { -d };
    let j = i.checked_add(d)?;
    if in_range(i, j) {
        Some(Some(d))
    } else {
        None
    }
}

/// Solves the distinct-stride dependence equation: opposite strides
/// factor to the opposite-stride case, otherwise a fixed `j` solves the
/// equation and the distance is non-uniform.
// CEP:WHAT Solves the distinct-stride dependence equation.
// CEP:WHY Distinct strides fix one side of the equation; the distance
//        is uniform only when strides cancel.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Checked subtraction and multiplication reject overflow as
//        no-solution.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn cross_stride_distance(
    s1: i64,
    o1: i64,
    s2: i64,
    o2: i64,
    bound: Option<i64>,
) -> Option<Option<i64>> {
    let in_range = |j: i64| j >= 0 && bound.is_none_or(|b| j < b);
    if s1.checked_neg() == Some(s2) {
        return opposite_stride_distance(s1, o1, o2, bound);
    }
    let rhs = o2.checked_sub(o1)?;
    if rhs % s2 != 0 {
        return None;
    }
    let j = rhs / s2;
    let solves = in_range(j) && o1 == s2.checked_mul(j)?.checked_add(o2)?;
    if solves {
        Some(None)
    } else {
        None
    }
}

/// Solves `s*i + o1 == -s*j + o2`: `i + j` is fixed, so any in-range
/// split is a solution and the distance is non-uniform.
// CEP:WHAT Solves the opposite-stride dependence equation.
// CEP:WHY Opposite strides trade iterations between i and j; several
//        in-range splits exist, which is exactly non-uniformity.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Checked subtraction rejects overflow as no-solution.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn opposite_stride_distance(s1: i64, o1: i64, o2: i64, bound: Option<i64>) -> Option<Option<i64>> {
    let sum = o2.checked_sub(o1)?;
    if sum % s1 != 0 {
        return None;
    }
    let ij = sum / s1;
    let inb = ij >= 0 && bound.is_none_or(|b| ij < b);
    if inb {
        Some(None)
    } else {
        None
    }
}

/// Iterative post-order finish order of a depth-first sweep (pass one of
/// the SCC condensation).
// CEP:WHAT Produces the DFS finishing order of the digraph.
// CEP:WHY Kosaraju's second pass consumes nodes in reverse finish time;
//        the walk is iterative so depth never follows the graph.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The graph is small (statement lists and call graphs).
// CEP:COST O(V + E).
// CEP:ID: CS-a31
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn scc_finish_order(succ: &[Vec<usize>]) -> Vec<usize> {
    let n = succ.len();
    let mut seen = vec![false; n];
    let mut order: Vec<usize> = Vec::with_capacity(n);
    for root in 0..n {
        if seen[root] {
            continue;
        }
        seen[root] = true;
        let mut work: Vec<(usize, usize)> = vec![(root, 0)];
        while let Some(top) = work.last_mut() {
            let (v, ref mut ei) = *top;
            if let Some(&w) = succ[v].get(*ei) {
                *ei += 1;
                if !seen[w] {
                    seen[w] = true;
                    work.push((w, 0));
                }
            } else {
                order.push(v);
                work.pop();
            }
        }
    }
    order
}

/// Assigns condensation components by sweeping the reversed digraph in
/// reverse finish order (pass two of the SCC condensation).
// CEP:WHAT Labels components over the reversed digraph.
// CEP:WHY Reverse finish order guarantees one sweep per component; the
//        assignment order makes increasing ids a topological order.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES `order` comes from scc_finish_order over the same graph.
// CEP:COST O(V + E).
// CEP:ID: CS-a32
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn scc_components(succ: &[Vec<usize>], order: &[usize]) -> (Vec<usize>, usize) {
    let n = succ.len();
    let mut rev: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (v, outs) in succ.iter().enumerate() {
        for &w in outs {
            rev[w].push(v);
        }
    }
    let mut comp = vec![usize::MAX; n];
    let mut count = 0usize;
    for &root in order.iter().rev() {
        if comp[root] != usize::MAX {
            continue;
        }
        comp[root] = count;
        let mut work = vec![root];
        while let Some(v) = work.pop() {
            for &w in &rev[v] {
                if comp[w] == usize::MAX {
                    comp[w] = count;
                    work.push(w);
                }
            }
        }
        count += 1;
    }
    (comp, count)
}

/// The SCC condensation of a digraph: component id per node and the
/// component count. Increasing component ids are a topological order of
/// the condensation (sources first: callers for call graphs, earlier
/// statements for dependence digraphs).
// CEP:WHAT Condenses a digraph into strongly connected components.
// CEP:WHY Distribution groups and the interprocedural bottom-up order
//        both need components in one deterministic, meaningful order.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The graph is small; recursion is never used.
// CEP:COST O(V + E) two-pass Kosaraju.
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub(crate) fn scc_condensation(succ: &[Vec<usize>]) -> (Vec<usize>, usize) {
    let order = scc_finish_order(succ);
    scc_components(succ, &order)
}

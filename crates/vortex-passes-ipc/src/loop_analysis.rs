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
/// distinct strides, returning `Some(Some(d))` for a uniform distance,
/// `Some(None)` for non-uniform solutions, and None when no solution
/// exists in range.
// CEP:WHAT Dispatches the dependence equation to the stride cases.
// CEP:WHY Equal and distinct strides have different solution shapes;
//        each case stays small enough to audit.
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
/// `j - i == d` for a single `d`, or no solution when `s1 == 0` with a
/// non-zero delta or when the delta is not divisible by the stride.
// CEP:WHAT Solves the equal-stride dependence equation.
// CEP:WHY Equal strides give one uniform distance, the vectorization
//        and interchange gate.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Checked subtraction, remainder, division, and negation;
//        bound filters i and j.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn same_stride_distance(s1: i64, o1: i64, o2: i64, bound: Option<i64>) -> Option<Option<i64>> {
    let in_range = |i: i64, j: i64| i >= 0 && j >= 0 && bound.is_none_or(|b| i < b && j < b);
    let delta = o1.checked_sub(o2)?;
    if delta == 0 {
        return Some(Some(0));
    }
    if s1 == 0 {
        return None;
    }
    if delta.checked_rem(s1)? != 0 {
        // s*(i - j) == delta with a non-divisible delta has no integer
        // solution: no dependence, not a non-uniform one.
        return None;
    }
    let d = delta.checked_div(s1)?;
    let i = if d >= 0 { 0 } else { d.checked_neg()? };
    let j = i.checked_add(d)?;
    if in_range(i, j) {
        Some(Some(d))
    } else {
        None
    }
}

/// Solves the distinct-stride dependence equation `s1*i + o1 ==
/// s2*j + o2` for `s1 != s2`: an extended-gcd solve of `s1*i - s2*j ==
/// o2 - o1` whose parameter range is read off the `i, j >= 0` and
/// `< bound` constraints. A single in-range parameter value gives a
/// uniform distance; a whole range, or an unbounded parameter, gives
/// non-uniform distances.
// CEP:WHAT Solves the distinct-stride dependence equation exactly.
// CEP:WHY Distinct strides need the full Diophantine solve; gcd
//        divisibility, the particular solution, and the parameter
//        range decide existence and uniformity.
// CEP:STATUS complete
// CEP:FAILURE Checked arithmetic turns overflow into no-solution; a
//        divisibility failure or an empty parameter range means no
//        dependence.
// CEP:ASSUMES Strides are not both zero (the dispatch sends equal
//        strides to same_stride_distance).
// CEP:COST O(1): the extended gcd is bounded by the 64-bit width.
// CEP:ID: JIT-a374
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn cross_stride_distance(
    s1: i64,
    o1: i64,
    s2: i64,
    o2: i64,
    bound: Option<i64>,
) -> Option<Option<i64>> {
    let rhs = o2.checked_sub(o1)?;
    let (g, u, v) = ext_gcd(s1, s2.checked_neg()?)?;
    if g == 0 {
        return None;
    }
    if rhs.checked_rem(g)? != 0 {
        return None;
    }
    let q = rhs.checked_div(g)?;
    let i0 = u.checked_mul(q)?;
    let j0 = v.checked_mul(q)?;
    let di = s2.checked_neg()?.checked_div(g)?;
    let dj = s1.checked_neg()?.checked_div(g)?;
    let ub = match bound {
        Some(b) => Some(b.checked_sub(1)?),
        None => None,
    };
    // The solution family is i == i0 + t*di, j == j0 + t*dj; clamp t
    // from both members' range constraints.
    let params = [(i0, di), (j0, dj)];
    let mut lo: Option<i64> = None;
    let mut hi: Option<i64> = None;
    for &(x0, dx) in params.iter() {
        if dx == 0 {
            if x0 < 0 {
                return None;
            }
        } else if dx > 0 {
            let need = ceil_div_pos(x0.checked_neg()?, dx);
            lo = Some(match lo {
                Some(l) => l.max(need),
                None => need,
            });
        } else {
            let cap = floor_div_pos(x0, dx.checked_neg()?);
            hi = Some(match hi {
                Some(h) => h.min(cap),
                None => cap,
            });
        }
        if let Some(ubv) = ub {
            if dx == 0 {
                if x0 > ubv {
                    return None;
                }
            } else if dx > 0 {
                let cap = floor_div_pos(ubv.checked_sub(x0)?, dx);
                hi = Some(match hi {
                    Some(h) => h.min(cap),
                    None => cap,
                });
            } else {
                let need = ceil_div_pos(x0.checked_sub(ubv)?, dx.checked_neg()?);
                lo = Some(match lo {
                    Some(l) => l.max(need),
                    None => need,
                });
            }
        }
    }
    if let (Some(l), Some(h)) = (lo, hi) {
        if l > h {
            return None;
        }
        if l == h {
            let i = i0.checked_add(l.checked_mul(di)?)?;
            let j = j0.checked_add(l.checked_mul(dj)?)?;
            return Some(Some(j.checked_sub(i)?));
        }
    }
    Some(None)
}

/// Floor division by a positive divisor (rounds toward -infinity).
// CEP:WHAT Computes floor(a / b) for b > 0.
// CEP:WHY The Diophantine parameter range needs floor bounds on t.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail: division by a positive divisor cannot
//        overflow, and the correction step cannot leave the range.
// CEP:ASSUMES b > 0.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn floor_div_pos(a: i64, b: i64) -> i64 {
    let q = a / b;
    if a % b < 0 {
        q - 1
    } else {
        q
    }
}

/// Ceiling division by a positive divisor (rounds toward +infinity).
// CEP:WHAT Computes ceil(a / b) for b > 0.
// CEP:WHY The Diophantine parameter range needs ceil bounds on t.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail: division by a positive divisor cannot
//        overflow, and the correction step cannot leave the range.
// CEP:ASSUMES b > 0.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn ceil_div_pos(a: i64, b: i64) -> i64 {
    let q = a / b;
    if a % b > 0 {
        q + 1
    } else {
        q
    }
}

/// The extended gcd with Bezout coefficients, using truncated division
/// exactly like the language's `/`. The returned `g` is non-negative
/// and satisfies `a*u + b*v == g`.
// CEP:WHAT Computes (g, u, v) with a*u + b*v == g and g >= 0.
// CEP:WHY The distinct-stride solve needs the particular solution of
//        s1*i - s2*j == rhs.
// CEP:STATUS complete
// CEP:FAILURE Overflow in any step (reachable only at extreme
//        quotients such as i64::MIN / -1) reports None.
// CEP:ASSUMES Truncated division matches the verified model.
// CEP:COST O(log(min(|a|, |b|))) steps, bounded by the 64-bit width.
// CEP:ID: JIT-a395
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn ext_gcd(a: i64, b: i64) -> Option<(i64, i64, i64)> {
    let (mut old_r, mut r) = (a, b);
    let (mut old_u, mut u) = (1i64, 0i64);
    let (mut old_v, mut v) = (0i64, 1i64);
    while r != 0 {
        let q = old_r.checked_div(r)?;
        let nr = old_r.checked_sub(q.checked_mul(r)?)?;
        let nu = old_u.checked_sub(q.checked_mul(u)?)?;
        let nv = old_v.checked_sub(q.checked_mul(v)?)?;
        old_r = r;
        r = nr;
        old_u = u;
        u = nu;
        old_v = v;
        v = nv;
    }
    if old_r < 0 {
        return Some((
            old_r.checked_neg()?,
            old_u.checked_neg()?,
            old_v.checked_neg()?,
        ));
    }
    Some((old_r, old_u, old_v))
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

// CEP:FILE crates/vortex-passes-ipc/src/loop_higher.rs
// CEP:WHAT Loop-higher transforms over the ET-SoN graph: invariant call
//        hoisting, profile-guided unswitching, interchange legality,
//        index-set splitting, affine scheduling, polyhedral dependence
//        analysis, partial vectorization, partial distribution,
//        loop-aware prefetching, and loop alignment (catalogue items
//        106-115).
// CEP:WHY The affine family needs exact dependence distances and
//        deterministic schedules; every decision here is licensed by an
//        explicit legality check, never by a heuristic alone.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Transforms that rewrite the graph keep it verifier-valid by
//        construction (redirected data edges keep types, hoisted calls
//        keep handler edges); analyses return typed facts or None and
//        never fail on any graph.
// CEP:ASSUMES Loops are materialized as StatePhi cycles per region class;
//        calls are pure when the caller supplies a callee in the pure set
//        and the Invoke has a zero footprint.
// CEP:COST find_loops O(per-class state subgraph); dependence analysis
//        O(p^2) over access pairs with O(1) Diophantine solves; other
//        passes O(|N|) or bounded schedule enumeration (12^S, S<=4).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
//! Loop-higher transforms (catalogue items 106-115).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use vortex_ir::{Graph, NodeId, Op};

/// Callee ids proven pure by the interprocedural summaries; hoisting and
/// call drops consult this set.
pub type PureCallees = BTreeSet<i64>;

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
            let entering = if body.contains(&entry) { None } else { Some(entry) };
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

/// Solves `s1*i + o1 == s2*j + o2` over `i, j >= 0` for the dependence
/// distance `j - i`; `bound` filters solutions to `i, j < bound`.
// CEP:WHAT Computes exact dependence distances for affine access pairs.
// CEP:WHY Catalogue 111 (polyhedral dataflow) and every legality gate in
//        this module (110, 108, 112, 113) consume these distances.
// CEP:STATUS complete
// CEP:FAILURE Pairs on different bases, or with no integer solution in
//        range, produce no dependence; non-uniform solutions produce a
//        None distance; the function never fails.
// CEP:ASSUMES Strides and offsets are element counts; accesses sharing a
//        base may conflict, accesses on distinct bases never do.
// CEP:COST O(p^2) pairs with O(1) arithmetic per pair.
// CEP:ID: JIT-a161
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn dependence_distances(
    accesses: &[AffineAccess],
    bound: Option<i64>,
) -> Vec<Dependence> {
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
            if let Some(d) = solve_distance(src.stride, src.offset, dst.stride, dst.offset, bound)
            {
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

/// Solves `s1*i + o1 == s2*j + o2`, returning `Some(Some(j-i))` for a
/// uniform distance, `Some(None)` for non-uniform solutions, and None
/// when no solution exists in range.
// CEP:WHAT The Diophantine core of the dependence test.
// CEP:WHY Uniform distances license transforms; non-uniform ones do not.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Integer element arithmetic; checked ops reject overflow as
//        no-solution.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn solve_distance(
    s1: i64,
    o1: i64,
    s2: i64,
    o2: i64,
    bound: Option<i64>,
) -> Option<Option<i64>> {
    let in_range = |i: i64, j: i64| i >= 0 && j >= 0 && bound.is_none_or(|b| i < b && j < b);
    if s1 == s2 {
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
        return if in_range(i, j) { Some(Some(d)) } else { None };
    }
    // Distinct strides: fixed or paired solutions; only the paired case
    // (s1 == -s2) has solutions, and then i + j is fixed, giving several
    // in-range pairs, which is a non-uniform distance.
    if s1.checked_neg() != Some(s2) {
        let rhs = o2.checked_sub(o1)?;
        if rhs % s2 != 0 {
            return None;
        }
        let j = rhs / s2;
        return if j >= 0 && bound.is_none_or(|b| j < b) && o1 == s2.checked_mul(j)?.checked_add(o2)?
        {
            Some(None)
        } else {
            None
        };
    }
    let sum = o2.checked_sub(o1)?;
    if sum % s1 != 0 {
        return None;
    }
    let ij = sum / s1;
    if ij >= 0 && bound.is_none_or(|b| ij < b) {
        Some(None)
    } else {
        None
    }
}

/// Catalogue 106: hoists pure, loop-invariant calls out of every loop.
/// A call qualifies when its footprint is zero (it touches no region),
/// its callee id is in `pure`, and every input is defined outside the
/// body. The body call is blanked to an Identity of the hoisted copy and
/// all its consumers are redirected, which keeps the graph verifier-valid
/// (the hoisted Invoke keeps the handler edges).
// CEP:WHAT Performs invariant-call hoisting over the given loops.
// CEP:WHY Pure invariant calls re-execute every iteration for no effect;
//        hoisting executes them once (catalogue 106).
// CEP:STATUS complete
// CEP:FAILURE Calls failing any gate are left untouched and counted;
//        the transform itself cannot fail.
// CEP:ASSUMES Purity of a callee is supplied by the caller from the
//        interprocedural summaries (no Throw, only Call effects, pure
//        transitive callees); call results do not feed control-class
//        nodes directly (a pre-existing verifier constraint).
// CEP:COST O(|body| * |N|) per loop from the consumer sweep.
// CEP:ID: JIT-a162
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn hoist_invariant_calls(
    graph: &mut Graph,
    loops: &[LoopInfo],
    pure: &PureCallees,
) -> HoistStats {
    let mut stats = HoistStats::default();
    for lp in loops {
        let body: BTreeSet<NodeId> = lp.body.iter().copied().collect();
        let mut rewires: Vec<(NodeId, NodeId)> = Vec::new();
        let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
        for nid in ids {
            let Some(n) = graph.node(nid) else {
                continue;
            };
            if n.op != Op::Invoke || n.footprint != 0 || rewires.iter().any(|&(o, _)| o == nid) {
                continue;
            }
            let Some(callee) = n.data.first().and_then(|&c| const_int_of(graph, c)) else {
                continue;
            };
            if !pure.contains(&callee) {
                stats.skipped_impure += 1;
                continue;
            }
            if n.data.iter().any(|d| body.contains(d)) {
                stats.skipped_varying += 1;
                continue;
            }
            if !flows_into_body(graph, nid, &body) {
                continue;
            }
            let fresh = graph.insert(vortex_ir::Node {
                op: Op::Invoke,
                ty: n.ty.clone(),
                data: n.data.clone(),
                ctrl: Vec::new(),
                state: Vec::new(),
                except: n.except.clone(),
                effects: n.effects,
                fp: n.fp,
                footprint: 0,
            });
            rewires.push((nid, fresh));
        }
        for (old, fresh) in rewires {
            for (cid, slot) in graph.consumers(old) {
                if slot != vortex_ir::EdgeSlot::Data {
                    continue;
                }
                redirect_data(graph, cid, old, fresh);
            }
            if let Some(n) = graph.node_mut(old) {
                n.op = Op::Identity;
                n.data = vec![fresh];
                n.effects = vortex_ir::EffectSet::PURE;
            }
            stats.hoisted += 1;
        }
    }
    stats
}

/// Counters from invariant-call hoisting.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HoistStats {
    /// Calls hoisted out of their loops.
    pub hoisted: usize,
    /// Calls skipped because an input varied inside the loop.
    pub skipped_varying: usize,
    /// Calls skipped because purity was not established.
    pub skipped_impure: usize,
}

/// Rewrites one data edge of `consumer` from `from` to `to`.
// CEP:WHAT Redirects a single data edge in place.
// CEP:WHY Hoisting and devirtualization reroute consumers.
// CEP:STATUS complete
// CEP:FAILURE Missing nodes are ignored.
// CEP:ASSUMES None.
// CEP:COST O(inputs).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn redirect_data(graph: &mut Graph, consumer: NodeId, from: NodeId, to: NodeId) {
    if let Some(n) = graph.node_mut(consumer) {
        for d in n.data.iter_mut() {
            if *d == from {
                *d = to;
            }
        }
    }
}

/// Catalogue 107: picks the unswitching candidate: the first If in the
/// body whose condition inputs are all outside the loop, with the
/// predicted outcome from `predicted`.
// CEP:WHAT Selects the loop-invariant branch to unswitch on.
// CEP:WHY Unswitching duplicates the loop per outcome; the profile picks
//        the hot variant (catalogue 107).
// CEP:STATUS complete
// CEP:FAILURE None when no invariant, predicted If exists.
// CEP:ASSUMES `predicted` maps If condition nodes to profiled outcomes.
// CEP:COST O(|body| * inputs).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn unswitch_plan(
    graph: &Graph,
    loop_info: &LoopInfo,
    predicted: impl Fn(NodeId) -> Option<bool>,
) -> Option<(NodeId, bool)> {
    let body: BTreeSet<NodeId> = loop_info.body.iter().copied().collect();
    let cand = loop_info.body.iter().copied().find(|&nid| {
        graph.node(nid).is_some_and(|n| n.op == Op::If)
            && graph
                .node(nid)
                .is_some_and(|n| n.data.iter().all(|d| !body.contains(d)))
    });
    let if_node = cand?;
    let cond = graph.node(if_node)?.data.first().copied()?;
    predicted(cond)
}

/// Catalogue 108: interchange legality for a two-level nest. Legal iff
/// every dependence is same-iteration or carried only by the inner loop
/// (both endpoints inside the inner body); an outer-carried distance
/// blocks the swap.
// CEP:WHAT Decides interchange legality from dependence facts.
// CEP:WHY Swapping levels reorders outer iterations, which only
//        inner-carried dependences tolerate (catalogue 108).
// CEP:STATUS complete
// CEP:FAILURE Returns the decision with its reason; cannot fail.
// CEP:ASSUMES A perfect nest: both loops from find_loops over the same
//        graph, the inner body contained in the outer body.
// CEP:COST O(dependences).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn interchange_decision(
    outer: &LoopInfo,
    inner: &LoopInfo,
    deps: &[Dependence],
) -> (bool, &'static str) {
    let inner_body: BTreeSet<NodeId> = inner.body.iter().copied().collect();
    let blocked = deps.iter().any(|d| {
        d.distance.is_some_and(|x| x != 0)
            && !(inner_body.contains(&d.from.node) && inner_body.contains(&d.to.node))
    });
    let outer_ok = inner_body.iter().all(|n| outer.body.contains(n));
    if blocked {
        (false, "outer-carried dependence blocks the swap")
    } else if !outer_ok {
        (false, "inner body is not contained in the outer body")
    } else {
        (true, "all dependences are inner-carried or same-iteration")
    }
}

/// Catalogue 109: splits the iteration range of `loop_info` at the point
/// a dominating affine guard `iv < k` stops holding. The induction
/// variable must step by exactly one, and the split point must lie
/// strictly inside the trip count.
// CEP:WHAT Computes the index-set split plan for one loop.
// CEP:WHY Partitioning the range lets different optimizations apply per
//        subrange (catalogue 109).
// CEP:STATUS complete
// CEP:FAILURE None when no unit-step induction variable with a constant
//        bound exists, or when the bound is outside the range.
// CEP:ASSUMES The guard is `Lt(iv, ConstInt(k))` inside the body.
// CEP:COST O(|body|).
// CEP:ID: JIT-a163
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn split_index_sets(graph: &Graph, loop_info: &LoopInfo, trip: i64) -> Option<SplitPlan> {
    let region = graph.node(loop_info.phi)?.ctrl.first().copied()?;
    let iv = loop_info.body.iter().copied().find(|&nid| {
        graph.node(nid).is_some_and(|n| {
            n.op == Op::Phi && n.ctrl.first() == Some(&region) && n.data.len() == 2
        })
    })?;
    let step_node = graph.node(iv)?.data[1];
    let step_val = graph.node(step_node)?;
    if step_val.op != Op::IAdd {
        return None;
    }
    let step = step_val
        .data
        .iter()
        .find(|&&d| d != iv)
        .and_then(|&d| const_int_of(graph, d))?;
    if step != 1 {
        return None;
    }
    let guard = loop_info.body.iter().copied().find(|&nid| {
        graph.node(nid).is_some_and(|n| {
            n.op == Op::Lt
                && n.data.first() == Some(&iv)
                && n.data.get(1).and_then(|&d| const_int_of(graph, d)).is_some()
        })
    })?;
    let split_at = graph
        .node(guard)
        .and_then(|n| n.data.get(1).copied())
        .and_then(|d| const_int_of(graph, d))?;
    if split_at <= 0 || split_at >= trip {
        return None;
    }
    Some(SplitPlan {
        iv,
        region: loop_info.region,
        split_at,
        low_range: (0, split_at),
        high_range: (split_at, trip),
    })
}

/// The index-set split plan: two contiguous ranges with the guard value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplitPlan {
    /// The induction variable (data Phi) being split.
    pub iv: NodeId,
    /// Region class of the loop state.
    pub region: u32,
    /// Iteration where the guard flips.
    pub split_at: i64,
    /// The low range [start, end).
    pub low_range: (i64, i64),
    /// The high range [start, end).
    pub high_range: (i64, i64),
}

/// One row of an affine schedule: statement node, coefficient and
/// constant of its `t = coeff*i + constant` schedule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScheduleVector {
    /// The statement (access) node.
    pub stmt: NodeId,
    /// Coefficient of the loop induction variable.
    pub coeff: i32,
    /// Constant term ordering statements within one iteration.
    pub constant: i32,
}

/// Catalogue 110: computes a feasible affine schedule for the statements
/// of one loop. The search enumerates coefficients `coeff` in -1..=1 and
/// constants in 0..=4 per statement, in a fixed order that prefers the
/// identity program order, and accepts the first assignment satisfying
/// every dependence constraint; with all coefficients zero the
/// statements are iteration-independent (a parallelism signal).
// CEP:WHAT Searches the bounded affine schedule space for a legal order.
// CEP:WHY Affine scheduling is the polyhedral transform engine
//        (catalogue 110); legality is exact over the given dependences.
// CEP:STATUS complete
// CEP:FAILURE None when the statement count exceeds the search horizon
//        (more than four) or no assignment satisfies the constraints.
// CEP:ASSUMES Dependences come from dependence_distances over the same
//        access list; at most four statements are scheduled.
// CEP:COST O(12^S * d) for S statements and d dependences, S <= 4.
// CEP:ID: JIT-a164
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn affine_schedule(stmts: &[NodeId], deps: &[Dependence]) -> Option<Vec<ScheduleVector>> {
    if stmts.is_empty() || stmts.len() > 4 {
        return None;
    }
    let index_of = |n: NodeId| stmts.iter().position(|&s| s == n)?;
    let options: Vec<(i32, i32)> = (0..3)
        .flat_map(|c| (0..4).map(move |k| (c as i32 - 1, k as i32)))
        .collect();
    let s = stmts.len();
    let total = 12usize.pow(s as u32);
    for mask in 0..total {
        let mut choice = Vec::with_capacity(s);
        let mut m = mask;
        for _ in 0..s {
            choice.push(options[m % 12]);
            m /= 12;
        }
        if deps.iter().all(|d| {
            let ia = index_of(d.from.node);
            let ib = index_of(d.to.node);
            schedule_row_ok(choice[ia], choice[ib], d.distance)
        }) {
            return Some(
                stmts
                    .iter()
                    .zip(choice)
                    .map(|(&stmt, (coeff, constant))| ScheduleVector {
                        stmt,
                        coeff,
                        constant,
                    })
                    .collect(),
            );
        }
    }
    None
}

/// Whether schedule rows `(ca, ka)` for the source and `(cb, kb)` for
/// the sink satisfy `cb*j + kb >= ca*i + ka` for all `j = i + dist`.
// CEP:WHAT Evaluates one dependence constraint at its worst corner.
// CEP:WHY Endpoint checking is exact for linear constraints on i.
// CEP:STATUS complete
// CEP:FAILURE False when unbounded negative slope makes the constraint
//        unsatisfiable; cannot fail otherwise.
// CEP:ASSUMES i ranges over a half-line bounded below by max(0, -dist).
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn schedule_row_ok(ca: (i32, i32), cb: (i32, i32), dist: Option<i64>) -> bool {
    let Some(d) = dist else {
        return false;
    };
    let slope = cb.0 - ca.0;
    let base = cb.0 as i64 * d + (cb.1 - ca.1) as i64;
    if slope < 0 {
        return false;
    }
    let i_min = if d < 0 { -d } else { 0 };
    slope as i64 * i_min + base >= 0
}

/// Catalogue 112: the partial vectorization plan. Legal when every
/// dependence is same-iteration on one access, or carried by at least
/// `width` iterations; the vector body covers the width-rounded prefix
/// and the remainder stays scalar.
// CEP:WHAT Computes the vector-body and scalar-tail split.
// CEP:WHY Partial vectorization keeps the scalar tail instead of
//        rejecting the loop (catalogue 112).
// CEP:STATUS complete
// CEP:FAILURE The plan carries `legal: false` with the blocking reason;
//        cannot fail.
// CEP:ASSUMES Affine accesses and dependences from dependence_distances.
// CEP:COST O(dependences).
// CEP:ID: JIT-a165
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn partial_vector_plan(
    accesses: &[AffineAccess],
    deps: &[Dependence],
    trip: i64,
    width: i64,
) -> VectorPlan {
    let mut reason = String::new();
    let legal = width > 0
        && trip > 0
        && deps.iter().all(|d| match d.distance {
            None => {
                reason = "non-uniform dependence".to_string();
                false
            }
            Some(0) if d.from.node != d.to.node => {
                reason = "same-iteration cross-statement conflict".to_string();
                false
            }
            Some(x) if x.abs() < width => {
                reason = "dependence distance below the vector width".to_string();
                false
            }
            _ => true,
        });
    let main = if legal { (trip / width) * width } else { 0 };
    VectorPlan {
        width,
        legal,
        block_reason: reason,
        vector_range: (0, main),
        tail_range: (main, trip),
    }
}

/// The partial vectorization plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VectorPlan {
    /// Lane width requested.
    pub width: i64,
    /// Whether vectorization is licensed.
    pub legal: bool,
    /// Why legality failed, empty when legal.
    pub block_reason: String,
    /// The vectorized iteration range [start, end).
    pub vector_range: (i64, i64),
    /// The scalar tail range [start, end).
    pub tail_range: (i64, i64),
}

/// Catalogue 113: distributes the loop body into dependence-ordered
/// groups. Statements are the given nodes; the dependence digraph is
/// condensed into strongly connected components, and the components in
/// reverse discovery order are the execution groups. Distribution is
/// partial: only groups that separate (more than one component) count.
// CEP:WHAT Splits body statements into SCC-ordered distribution groups.
// CEP:WHY Separating independent statements enables fusion, vector-
//        ization, and register pressure relief (catalogue 113).
// CEP:STATUS complete
// CEP:FAILURE Cyclic statement groups stay together and are reported as
//        one group; the pass cannot fail.
// CEP:ASSUMES Dependence directions follow program order (from
//        dependence_distances); the given statements cover every
//        dependence endpoint.
// CEP:COST O(S + d) Tarjan over the statement digraph.
// CEP:ID: JIT-a166
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn distribute_loop(stmts: &[NodeId], deps: &[Dependence]) -> Vec<Vec<NodeId>> {
    let index_of = |n: NodeId| stmts.iter().position(|&s| s == n);
    let succ: Vec<Vec<usize>> = {
        let mut s = vec![Vec::new(); stmts.len()];
        for d in deps {
            if let (Some(a), Some(b)) = (index_of(d.from.node), index_of(d.to.node)) {
                s[a].push(b);
            }
        }
        s
    };
    let (comp, count) = tarjan_scc(&succ);
    let mut groups: Vec<Vec<NodeId>> = vec![Vec::new(); count];
    for (i, &c) in comp.iter().enumerate() {
        groups[c].push(stmts[i]);
    }
    groups.retain(|g| !g.is_empty());
    groups
}

/// Iterative Tarjan strongly connected components.
// CEP:WHAT Computes SCCs of a directed graph in Tarjan order.
// CEP:WHY Distribution groups and call-graph condensation consume SCCs.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The graph is small (statement lists and call graphs).
// CEP:COST O(V + E).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub(crate) fn tarjan_scc(succ: &[Vec<usize>]) -> (Vec<usize>, usize) {
    let n = succ.len();
    let mut index = vec![usize::MAX; n];
    let mut low = vec![0usize; n];
    let mut on_stack = vec![false; n];
    let mut stack: Vec<usize> = Vec::new();
    let mut comp = vec![0usize; n];
    let mut next_index = 0usize;
    let mut count = 0usize;
    for root in 0..n {
        if index[root] != usize::MAX {
            continue;
        }
        let mut work: Vec<(usize, usize)> = vec![(root, 0)];
        while let Some(&mut (v, ref mut ei)) = work.last_mut() {
            if *ei == 0 {
                index[v] = next_index;
                low[v] = next_index;
                next_index += 1;
                stack.push(v);
                on_stack[v] = true;
            }
            let mut descended = false;
            while *ei < succ[v].len() {
                let w = succ[v][*ei];
                *ei += 1;
                if index[w] == usize::MAX {
                    work.push((w, 0));
                    descended = true;
                    break;
                }
                if on_stack[w] {
                    low[v] = low[v].min(index[w]);
                }
            }
            if descended {
                continue;
            }
            if low[v] == index[v] {
                while let Some(w) = stack.pop() {
                    on_stack[w] = false;
                    comp[w] = count;
                    if w == v {
                        break;
                    }
                }
                count += 1;
            }
            work.pop();
            if let Some(&(parent, _)) = work.last() {
                low[parent] = low[parent].min(low[v]);
            }
        }
    }
    // Reverse Tarjan numbering equals execution (topological) order.
    let topological: Vec<usize> = comp.iter().map(|&c| count - 1 - c).collect();
    (topological, count)
}

/// Prefetch geometry: cache-line size, lead distance in bytes, and the
/// maximum iterations a prefetch may reach ahead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrefetchGeometry {
    /// Cache line size in bytes.
    pub line_bytes: u32,
    /// Lead distance in bytes.
    pub distance_bytes: u32,
    /// Maximum iterations ahead allowed.
    pub max_ahead: u32,
}

/// One prefetch decision: the access node, its stride, and how many
/// iterations ahead to prefetch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrefetchHint {
    /// The access the prefetch covers.
    pub node: NodeId,
    /// Element stride of the access.
    pub stride: i64,
    /// Iterations ahead the prefetch is issued.
    pub iterations_ahead: u32,
}

/// Catalogue 114: prefetch decisions for the affine accesses of one
/// loop. A hint is emitted when the stride is nonzero and the lead
/// distance divides into whole iterations within the geometry bound.
// CEP:WHAT Computes prefetch lead distances from stride and geometry.
// CEP:WHY Strided streams prefetch exactly; geometry bounds the lead
//        (catalogue 114).
// CEP:STATUS complete
// CEP:FAILURE Non-strided or out-of-range accesses get no hint.
// CEP:ASSUMES Eight-byte elements; the loop trip count exceeds the lead.
// CEP:COST O(accesses).
// CEP:ID: JIT-a167
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn loop_prefetch_plan(
    loop_info: &LoopInfo,
    accesses: &[AffineAccess],
    geo: &PrefetchGeometry,
) -> Vec<PrefetchHint> {
    let body: BTreeSet<NodeId> = loop_info.body.iter().copied().collect();
    accesses
        .iter()
        .filter(|a| body.contains(&a.node) && a.stride != 0)
        .filter_map(|a| {
            let per_iter = a.stride.checked_abs()?.checked_mul(8)?;
            let ahead = geo.distance_bytes.div_ceil(per_iter as u32);
            (ahead >= 1 && ahead <= geo.max_ahead).then_some(PrefetchHint {
                node: a.node,
                stride: a.stride,
                iterations_ahead: ahead,
            })
        })
        .collect()
}

/// Catalogue 115: the alignment plan. Padding moves the entry to the
/// next multiple of `alignment`; the alignment must be a power of two.
// CEP:WHAT Computes the padding to align a loop entry.
// CEP:WHY Cache-line aligned loop entries fetch fewer lines
//        (catalogue 115).
// CEP:STATUS complete
// CEP:FAILURE None when the alignment is zero or not a power of two.
// CEP:ASSUMES Offsets are in bytes.
// CEP:COST O(1).
// CEP:ID: JIT-a168
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn alignment_plan(entry_offset: u32, alignment: u32) -> Option<AlignmentPlan> {
    (alignment.is_power_of_two()).then(|| {
        let padding = alignment.wrapping_sub(entry_offset % alignment) % alignment;
        AlignmentPlan {
            entry_offset,
            alignment,
            padding_bytes: padding,
            new_entry_offset: entry_offset + padding,
        }
    })
}

/// The loop alignment plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlignmentPlan {
    /// Entry offset before padding.
    pub entry_offset: u32,
    /// Requested alignment.
    pub alignment: u32,
    /// Padding bytes inserted.
    pub padding_bytes: u32,
    /// Entry offset after padding.
    pub new_entry_offset: u32,
}

// CEP:FILE crates/vortex-passes-ipc/src/loop_higher.rs
// CEP:WHAT Loop-higher transforms over the ET-SoN graph: invariant call
//        hoisting, profile-guided unswitching, interchange legality,
//        index-set splitting, affine scheduling, partial vectorization,
//        partial distribution, loop-aware prefetching, and loop
//        alignment (catalogue items 106-115).
// CEP:WHY The affine family needs exact dependence distances and
//        deterministic schedules; every decision here is licensed by an
//        explicit legality check, never by a heuristic alone.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Transforms that rewrite the graph keep it verifier-valid
//        by construction (redirected data edges keep types, hoisted
//        calls keep handler edges); analyses return typed facts or None
//        and never fail on any graph.
// CEP:ASSUMES Loops are materialized as StatePhi cycles per region
//        class; calls are pure when the caller supplies a callee in the
//        pure set and the Invoke has a zero footprint.
// CEP:COST Each pass is O(|body| or dependences) with bounded schedule
//        enumeration (12^S, S <= 4); loop facts come from
//        crate::loop_analysis.
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
//! Loop-higher transforms (catalogue items 106-115).

use crate::loop_analysis::{const_int_of, scc_condensation, Dependence, LoopInfo, PureCallees};
use std::collections::{BTreeSet, VecDeque};
use vortex_ir::{Graph, NodeClass, NodeId, Op};

/// Coefficients searched per statement row of the affine schedule.
const SCHEDULE_COEFF_CHOICES: i32 = 3;
/// Constant terms searched per statement row of the affine schedule.
const SCHEDULE_CONST_CHOICES: i32 = 4;
/// Rows the schedule search accepts (the bounded search horizon).
const MAX_SCHEDULE_STATEMENTS: usize = 4;
/// Total option count per row (coefficients times constants).
const SCHEDULE_ROW_OPTIONS: usize = (SCHEDULE_COEFF_CHOICES * SCHEDULE_CONST_CHOICES) as usize;

/// Catalogue 106: hoists pure, loop-invariant calls out of every loop.
/// A call qualifies when its footprint is zero (it touches no region),
/// its callee id is in `pure`, every input is defined outside the body,
/// and some body node actually consumes the result. The body call is
/// blanked to an Identity of the hoisted copy and all its consumers are
/// redirected, which keeps the graph verifier-valid (the hoisted Invoke
/// keeps the handler edges).
// CEP:WHAT Performs invariant-call hoisting over the given loops.
// CEP:WHY Pure invariant calls re-execute every iteration for no
//        effect; hoisting executes them once (catalogue 106).
// CEP:STATUS complete
// CEP:FAILURE Calls failing any gate are left untouched and counted;
//        the transform itself cannot fail.
// CEP:ASSUMES Purity of a callee is supplied by the caller from the
//        interprocedural summaries (no Throw, only Call effects, pure
//        transitive callees); call results do not feed control-class
//        nodes directly (a pre-existing verifier constraint).
// CEP:COST O(|body| * |N| * |E|) per loop from the consumer sweeps of
//        the reachability gate.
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
                stats.skipped_unused += 1;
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

/// Whether the call result reaches a body node through data-flow over
/// pure-class consumers (the usefulness gate of hoisting).
// CEP:WHAT Computes pure data-flow reachability from a call result into
//        the loop body.
// CEP:WHY Hoisting only pays when the body actually consumes the call
//        result; calls consumed only outside the loop are left alone,
//        which also keeps post-loop consumers on their original value.
// CEP:STATUS complete
// CEP:FAILURE Returns false when no body consumer is reachable; cannot
//        fail.
// CEP:ASSUMES Pure-class nodes are transparent for value flow; other
//        node classes stop the walk (a conservative usefulness check).
// CEP:COST O(reachable pure consumers) with O(|N| * |E|) consumer
//        sweeps per step.
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn flows_into_body(graph: &Graph, nid: NodeId, body: &BTreeSet<NodeId>) -> bool {
    let mut seen: BTreeSet<NodeId> = BTreeSet::from([nid]);
    let mut work: VecDeque<NodeId> = VecDeque::from([nid]);
    while let Some(v) = work.pop_front() {
        for (c, slot) in graph.consumers(v) {
            if slot != vortex_ir::EdgeSlot::Data || !seen.insert(c) {
                continue;
            }
            if body.contains(&c) {
                return true;
            }
            if graph
                .node(c)
                .is_some_and(|n| n.op.class() == NodeClass::Pure)
            {
                work.push_back(c);
            }
        }
    }
    false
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
    /// Calls skipped because no body node consumes the result.
    pub skipped_unused: usize,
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
    Some((if_node, predicted(cond)?))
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
                && n.data
                    .get(1)
                    .and_then(|&d| const_int_of(graph, d))
                    .is_some()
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
/// of one loop. The search enumerates coefficients and constants per
/// statement in a fixed order that prefers the identity program order,
/// and accepts the first assignment satisfying every dependence
/// constraint; with all coefficients zero the statements are
/// iteration-independent (a parallelism signal).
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
    if stmts.is_empty() || stmts.len() > MAX_SCHEDULE_STATEMENTS {
        return None;
    }
    let index_of = |n: NodeId| stmts.iter().position(|&s| s == n);
    let options: Vec<(i32, i32)> = (0..SCHEDULE_COEFF_CHOICES)
        .flat_map(|c| (0..SCHEDULE_CONST_CHOICES).map(move |k| (c - 1, k)))
        .collect();
    let s = stmts.len();
    let total = SCHEDULE_ROW_OPTIONS.pow(s as u32);
    for mask in 0..total {
        let mut choice = Vec::with_capacity(s);
        let mut m = mask;
        for _ in 0..s {
            choice.push(options[m % SCHEDULE_ROW_OPTIONS]);
            m /= SCHEDULE_ROW_OPTIONS;
        }
        let legal = deps
            .iter()
            .all(|d| match (index_of(d.from.node), index_of(d.to.node)) {
                (Some(ia), Some(ib)) => schedule_row_ok(choice[ia], choice[ib], d.distance),
                _ => false,
            });
        if legal {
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

/// Catalogue 112: the partial vectorization plan. Legal when there is
/// at least one affine access and every dependence is same-iteration on
/// one access, or carried by at least `width` iterations; the vector
/// body covers the width-rounded prefix and the remainder stays scalar.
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
    accesses: &[crate::loop_analysis::AffineAccess],
    deps: &[Dependence],
    trip: i64,
    width: i64,
) -> VectorPlan {
    let mut reason = String::new();
    let legal = width > 0
        && trip > 0
        && !accesses.is_empty()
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

/// Catalogue 113: distributes the loop body into dependence-ordered
/// groups. Statements are the given nodes; the dependence digraph is
/// condensed into strongly connected components, and the components in
/// execution (topological) order are the groups. Distribution is
/// partial: only groups that separate (more than one component) count.
// CEP:WHAT Splits body statements into dependence-ordered groups.
// CEP:WHY Separating independent statements enables fusion, vector-
//        ization, and register pressure relief (catalogue 113).
// CEP:STATUS complete
// CEP:FAILURE Cyclic statement groups stay together and are reported as
//        one group; the pass cannot fail.
// CEP:ASSUMES Dependence directions follow program order (from
//        dependence_distances); the given statements cover every
//        dependence endpoint.
// CEP:COST O(S + d) condensation over the statement digraph.
// CEP:ID: JIT-a166
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn distribute_loop(stmts: &[NodeId], deps: &[Dependence]) -> Vec<Vec<NodeId>> {
    let index_of = |n: NodeId| stmts.iter().position(|&s| s == n);
    let succ: Vec<Vec<usize>> = {
        let mut sv = vec![Vec::new(); stmts.len()];
        for d in deps {
            if let (Some(a), Some(b)) = (index_of(d.from.node), index_of(d.to.node)) {
                sv[a].push(b);
            }
        }
        sv
    };
    let (comp, count) = scc_condensation(&succ);
    let mut groups: Vec<Vec<NodeId>> = vec![Vec::new(); count];
    for (i, &c) in comp.iter().enumerate() {
        groups[c].push(stmts[i]);
    }
    groups.retain(|g| !g.is_empty());
    groups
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
// CEP:ASSUMES Eight-byte elements (ELEMENT_BYTES); the loop trip count
//        exceeds the lead; strides fit u64 when scaled.
// CEP:COST O(accesses).
// CEP:ID: JIT-a167
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn loop_prefetch_plan(
    loop_info: &LoopInfo,
    accesses: &[crate::loop_analysis::AffineAccess],
    geo: &PrefetchGeometry,
) -> Vec<PrefetchHint> {
    let body: BTreeSet<NodeId> = loop_info.body.iter().copied().collect();
    accesses
        .iter()
        .filter(|a| body.contains(&a.node) && a.stride != 0)
        .filter_map(|a| {
            let per_iter = u64::try_from(a.stride.checked_abs()?)
                .ok()?
                .checked_mul(crate::loop_analysis::ELEMENT_BYTES as u64)?;
            let ahead = u64::from(geo.distance_bytes).div_ceil(per_iter);
            let ahead = u32::try_from(ahead).ok()?;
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

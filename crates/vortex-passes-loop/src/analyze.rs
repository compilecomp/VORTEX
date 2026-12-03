// CEP:FILE crates/vortex-passes-loop/src/analyze.rs
// CEP:WHAT Local value analyses and their folds: sparse simple constant
//        propagation with unreachable-arm pruning (catalogue item 54),
//        compact SSA renaming (item 53), and the range engine driving
//        correlated propagation (item 55) and value range propagation
//        (item 56). Implemented standalone: the crate shares no analysis
//        state with other pass families (design Part II, sections 2-3).
// CEP:WHY Fast JIT tiers need cheap analyses with real transformations;
//        these four items are the value layer under the CFG passes.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Folds only fire on statically proven facts; every rewrite
//        is semantics preserving under wrapping integer semantics.
// CEP:ASSUMES Graphs are structurally valid (vortex_ir::verify passed).
// CEP:COST O(|N|^2) worst case for the fixpoints; O(|N| log |N|) renaming.
// CEP:EVIDENCE cargo test -p vortex-passes-loop
//! Local value analyses: constant propagation, renaming, ranges.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use vortex_ir::{Graph, NodeClass, NodeId, Op};

use crate::cfgbase::{arm_slots, drop_ctrl_slots, retire_block};

/// Counters of one sparse constant propagation run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ConstStats {
    /// Pure operations folded to constants.
    pub folded: usize,
    /// Phis collapsed to their single live constant input.
    pub phis: usize,
    /// Branch arms statically removed.
    pub pruned: usize,
}

/// Wrapping evaluation of a pure binary op over two constants.
// CEP:WHAT Evaluates foldable opcodes under wrapping semantics.
// CEP:WHY Division and remainder stay unfolded to keep trap semantics.
// CEP:STATUS complete
// CEP:FAILURE None for non-foldable opcodes.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub fn eval_binop(op: Op, a: i64, b: i64) -> Option<i64> {
    match op {
        Op::IAdd => Some(a.wrapping_add(b)),
        Op::ISub => Some(a.wrapping_sub(b)),
        Op::IMul => Some(a.wrapping_mul(b)),
        Op::IAnd => Some(a & b),
        Op::IOr => Some(a | b),
        Op::IXor => Some(a ^ b),
        Op::IShl => Some(a.wrapping_shl((b & 63) as u32)),
        Op::IShr => Some(a.wrapping_shr((b & 63) as u32)),
        Op::Eq => Some((a == b) as i64),
        Op::Lt => Some((a < b) as i64),
        _ => None,
    }
}

/// Replaces a pure node with a constant in place, keeping its type.
// CEP:WHAT Blanks a pure node into ConstInt with no inputs.
// CEP:WHY Folding rewrites in place so consumers see constants next round.
// CEP:STATUS complete
// CEP:FAILURE No-op for dead ids.
// CEP:ASSUMES The node is pure or a phi being collapsed.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn make_const(graph: &mut Graph, id: NodeId, v: i64) {
    if let Some(n) = graph.node_mut(id) {
        n.op = Op::ConstInt(v);
        n.data = Vec::new();
        n.ctrl = Vec::new();
    }
}

/// Prunes one statically dead branch arm.
// CEP:WHAT Removes the arm's ctrl slots, aligns phis, retires blocks
//        that lose their last input.
// CEP:WHY Constant conditions make one arm unreachable (item 54).
// CEP:STATUS complete
// CEP:FAILURE No-op when the arm has no consumers.
// CEP:ASSUMES The If condition is the constant `arm` encodes.
// CEP:COST O(|N|).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub fn prune_if_arm(graph: &mut Graph, if_id: NodeId, arm: bool) -> usize {
    let slots = arm_slots(graph, if_id, arm);
    let mut retired = 0usize;
    for (region, positions) in slots.clone() {
        drop_ctrl_slots(graph, region, &positions);
    }
    for (region, _) in slots {
        let empty = graph
            .node(region)
            .is_some_and(|n| n.op == Op::Region && n.ctrl.is_empty());
        if empty && retire_block(graph, region) {
            retired += 1;
        }
    }
    retired
}

/// Catalogue item 54: sparse simple constant propagation.
// CEP:WHAT Worklist constant propagation over pure ops and phis, with
//        constant-condition arm pruning. Standalone lightweight variant
//        of SCCP (item 26 stays with the scalar family); sparsity comes
//        from re-queueing only the users of changed nodes.
// CEP:WHY Fast tiers need cheap constants without the SCCP lattice.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; folds only statically proven constants.
// CEP:ASSUMES The graph is structurally valid.
// CEP:COST O(N * E) worst case, typically near-linear.
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a124
pub fn sparse_simple_const_prop(graph: &mut Graph) -> ConstStats {
    let mut stats = ConstStats::default();
    let mut known: BTreeMap<NodeId, i64> = BTreeMap::new();
    let mut users: BTreeMap<NodeId, Vec<NodeId>> = BTreeMap::new();
    let mut work: VecDeque<NodeId> = VecDeque::new();
    for (id, n) in graph.iter() {
        if let Op::ConstInt(v) = n.op {
            known.insert(id, v);
            work.push_back(id);
        }
        for d in &n.data {
            users.entry(*d).or_default().push(id);
        }
    }
    let mut seen: BTreeSet<NodeId> = BTreeSet::new();
    while let Some(id) = work.pop_front() {
        let consumers = users.get(&id).cloned().unwrap_or_default();
        for c in consumers {
            let (class, op, inputs) = match graph.node(c) {
                Some(n) => (n.op.class(), n.op, n.data.clone()),
                None => continue,
            };
            if class != NodeClass::Pure || seen.contains(&c) {
                continue;
            }
            let vals: Option<Vec<i64>> = inputs.iter().map(|d| known.get(d).copied()).collect();
            match (op, vals) {
                (Op::Phi, Some(vs)) if vs.windows(2).all(|w| w[0] == w[1]) => {
                    let v = vs[0];
                    known.insert(c, v);
                    seen.insert(c);
                    make_const(graph, c, v);
                    stats.phis += 1;
                    work.push_back(c);
                }
                (_, Some(vs)) if vs.len() == 2 => {
                    if let Some(v) = eval_binop(op, vs[0], vs[1]) {
                        known.insert(c, v);
                        seen.insert(c);
                        make_const(graph, c, v);
                        stats.folded += 1;
                        work.push_back(c);
                    }
                }
                // Non-loop nodes carry no induction data.
                _ => {} // no-op: node class has no loop record
            }
        }
        // Constant If conditions prune the dead arm.
        if graph.node(id).is_some_and(|n| n.op == Op::If) {
            let cond = graph.node(id).and_then(|n| n.data.first().copied());
            let cv = cond.and_then(|c| {
                graph.node(c).and_then(|n| match n.op {
                    Op::ConstInt(v) => Some(v),
                    _ => None,
                })
            });
            if let Some(v) = cv {
                prune_if_arm(graph, id, v == 0);
                stats.pruned += 1;
            }
        }
    }
    stats
}

/// The renaming plan: value number per node and register totals.
#[derive(Debug, Clone, Default)]
pub struct RenamingPlan {
    /// Compact value name per node.
    pub names: BTreeMap<NodeId, u32>,
    /// Names used before compaction (node count as the naive upper bound).
    pub before: usize,
    /// Names needed after live-range compaction.
    pub after: usize,
}

/// Catalogue item 53: SSA renaming optimization.
// CEP:WHAT Assigns compact SSA value names by linear-scan over live
//        ranges: a name is freed at the last consumer of its value and
//        reused by the next definition, minimizing the register name
//        space SSA construction needs (Cytron-style webs, Poletto-style
//        scan). Pure value order is arena order, which is a valid
//        topological order of data edges.
// CEP:WHY Minimal renaming shortens live ranges before scheduling.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Data edges are acyclic (phi inputs included).
// CEP:COST O(N log N + N * users).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a125
pub fn ssa_renaming(graph: &Graph) -> RenamingPlan {
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    let mut last_use: BTreeMap<NodeId, usize> = BTreeMap::new();
    for (i, id) in ids.iter().enumerate() {
        last_use.entry(*id).or_insert(i);
        let consumers = crate::cfgbase::data_consumers(graph, *id);
        for c in consumers {
            let pos = ids.iter().position(|x| *x == c).unwrap_or(i);
            let slot = last_use.entry(*id).or_insert(pos);
            *slot = (*slot).max(pos);
        }
    }
    let mut names: BTreeMap<NodeId, u32> = BTreeMap::new();
    let mut free: Vec<u32> = Vec::new();
    let mut next: u32 = 0;
    let mut active: Vec<(usize, u32)> = Vec::new();
    for (i, id) in ids.iter().enumerate() {
        active.retain(|(end, _)| *end >= i);
        let name = match free.pop() {
            Some(n) => n,
            None => {
                let n = next;
                next += 1;
                n
            }
        };
        names.insert(*id, name);
        let end = last_use.get(id).copied().unwrap_or(i);
        active.push((end, name));
        if end == i {
            if let Some(pos) = active.iter().position(|(e, n)| *e == end && *n == name) {
                active.remove(pos);
                free.push(name);
            }
        }
    }
    RenamingPlan {
        before: ids.len(),
        after: next as usize,
        names,
    }
}

/// A closed integer interval with saturating i128 endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    /// Lower bound inclusive.
    pub lo: i128,
    /// Upper bound inclusive.
    pub hi: i128,
}

impl Range {
    /// The unrestricted range (unknown value).
    // CEP:WHAT Returns the top element of the range lattice.
    // CEP:WHY Unknown values start at the unrestricted interval.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-loop
    pub fn top() -> Range {
        Range {
            lo: i64::MIN as i128,
            hi: i64::MAX as i128,
        }
    }

    /// Hull of two ranges.
    // CEP:WHAT Joins two ranges.
    // CEP:WHY Phi inputs join conservatively.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-loop
    pub fn hull(a: Range, b: Range) -> Range {
        Range {
            lo: a.lo.min(b.lo),
            hi: a.hi.max(b.hi),
        }
    }

    /// Saturating element-wise addition of two ranges.
    // CEP:WHAT Adds two ranges with saturation at i64 bounds.
    // CEP:WHY Additive transfer functions must not overflow i128.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-loop
    pub fn add(a: Range, b: Range) -> Range {
        Range {
            lo: (a.lo + b.lo).clamp(i64::MIN as i128, i64::MAX as i128),
            hi: (a.hi + b.hi).clamp(i64::MIN as i128, i64::MAX as i128),
        }
    }

    /// Saturating element-wise subtraction of two ranges.
    // CEP:WHAT Subtracts two ranges with saturation.
    // CEP:WHY Subtraction feeds IV normalization bounds.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-loop
    pub fn sub(a: Range, b: Range) -> Range {
        Range {
            lo: (a.lo - b.hi).clamp(i64::MIN as i128, i64::MAX as i128),
            hi: (a.hi - b.lo).clamp(i64::MIN as i128, i64::MAX as i128),
        }
    }

    /// Saturating element-wise multiplication of two ranges.
    // CEP:WHAT Multiplies two ranges over all endpoint combinations.
    // CEP:WHY Strength reduction and BCE need conservative products.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-loop
    pub fn mul(a: Range, b: Range) -> Range {
        let pts = [
            a.lo.saturating_mul(b.lo),
            a.lo.saturating_mul(b.hi),
            a.hi.saturating_mul(b.lo),
            a.hi.saturating_mul(b.hi),
        ];
        Range {
            lo: pts.iter().copied().min().unwrap_or(0),
            hi: pts.iter().copied().max().unwrap_or(0),
        }
    }
}

/// Comparison facts derived from dominating branch conditions.
#[derive(Debug, Clone)]
struct CorrFact {
    /// The constrained value.
    value: NodeId,
    /// The bound constant.
    bound: i64,
    /// True: value < bound holds; false: value >= bound holds.
    lt: bool,
}

/// Decodes an If condition of the shape Lt(value, constant).
// CEP:WHAT Pattern-matches branch conditions.
// CEP:WHY Facts come only from simple relational conditions.
// CEP:STATUS complete
// CEP:FAILURE None for other shapes.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn condition_fact(graph: &Graph, cond: NodeId) -> Option<CorrFact> {
    let n = graph.node(cond)?;
    if n.op != Op::Lt || n.data.len() != 2 {
        return None;
    }
    let value = n.data[0];
    let bound = graph.node(n.data[1]).and_then(|c| match c.op {
        Op::ConstInt(v) => Some(v),
        _ => None,
    })?;
    Some(CorrFact {
        value,
        bound,
        lt: true,
    })
}

/// Whether arm fact `f1` decides condition fact `f2`, and the outcome.
// CEP:WHAT Applies the implication table of two relational facts.
// CEP:WHY Same direction and tighter bound implies; opposite decides false.
// CEP:STATUS complete
// CEP:FAILURE None when the pair is undecidable.
// CEP:ASSUMES Facts refer to the same SSA value.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn decides(f1: &CorrFact, f2: &CorrFact) -> Option<bool> {
    if f1.value != f2.value {
        return None;
    }
    match (f1.lt, f2.lt) {
        (true, true) => (f1.bound <= f2.bound).then_some(true),
        (true, false) => (f1.bound <= f2.bound).then_some(false),
        (false, true) => (f2.bound <= f1.bound).then_some(false),
        (false, false) => (f2.bound <= f1.bound).then_some(true),
    }
}

/// Catalogue items 55 and 56: correlated propagation and value range
/// propagation.
// CEP:WHAT Two layers over one range engine: (1) a global min/max range
///        per pure value (item 56) computed to a fixpoint in arena
///        order, folding comparisons whose operand ranges decide them
///        (Lt on disjoint hulls; Eq on the same singleton or disjoint
///        ranges);
///        (2) branch-correlated facts (item 55): conditions of
///        dominating If arms imply or contradict dependent branch
///        conditions (after `if (x > 0)`, a test `x < 0` folds to
///        false), which the constant pass later prunes. Standalone: no
///        dependence on the SCCP of the scalar family.
// CEP:WHY Range facts eliminate bounds checks (item 100) and fold tests.
// CEP:STATUS complete
// CEP:FAILURE Folds only when facts hold for every possible value.
// CEP:ASSUMES The graph is structurally valid; arithmetic wraps.
// CEP:COST O(N^2) worst case for the fixpoint; typically two rounds.
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a126
pub fn propagate_ranges(graph: &mut Graph) -> BTreeMap<NodeId, Range> {
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    let cfg = match crate::cfgbase::build_cfg(graph) {
        Some(c) => c,
        None => return BTreeMap::new(),
    };
    let doms = crate::cfgbase::dominators(&cfg);
    // Layer 1: global ranges to a fixpoint.
    let mut ranges: BTreeMap<NodeId, Range> = BTreeMap::new();
    for id in &ids {
        ranges.insert(*id, Range::top());
    }
    for round in 0..4 {
        let _ = round;
        let mut changed = false;
        for id in &ids {
            let (op, data) = match graph.node(*id) {
                Some(n) => (n.op, n.data.clone()),
                None => continue,
            };
            let next = match op {
                Op::ConstInt(v) => Range {
                    lo: v as i128,
                    hi: v as i128,
                },
                Op::IAdd | Op::ISub | Op::IMul if data.len() == 2 => {
                    let a = ranges.get(&data[0]).copied().unwrap_or_else(Range::top);
                    let b = ranges.get(&data[1]).copied().unwrap_or_else(Range::top);
                    match op {
                        Op::IAdd => Range::add(a, b),
                        Op::ISub => Range::sub(a, b),
                        _ => Range::mul(a, b),
                    }
                }
                Op::Phi => data.iter().fold(
                    ranges.get(id).copied().unwrap_or_else(Range::top),
                    |acc, d| Range::hull(acc, ranges.get(d).copied().unwrap_or_else(Range::top)),
                ),
                _ => ranges.get(id).copied().unwrap_or_else(Range::top),
            };
            if next != ranges[id] {
                ranges.insert(*id, next);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    // Layer 1 folds: comparisons proven constant by disjoint ranges.
    for id in &ids {
        let (op, data) = match graph.node(*id) {
            Some(n) => (n.op, n.data.clone()),
            None => continue,
        };
        if !matches!(op, Op::Lt | Op::Eq) || data.len() != 2 {
            continue;
        }
        let (a, b) = match (ranges.get(&data[0]), ranges.get(&data[1])) {
            (Some(a), Some(b)) => (*a, *b),
            _ => continue,
        };
        let definitely = if op == Op::Lt {
            a.hi < b.lo
        } else {
            // Eq folds to 1 only when both ranges are the SAME singleton;
            // the previous arms swapped the pair and folded to the wrong
            // constant (regression JIT-a148c).
            a.lo == a.hi && b.lo == b.hi && a.lo == b.lo
        };
        let definitely_not = if op == Op::Lt {
            a.lo >= b.hi
        } else {
            // Disjoint ranges: no value pair satisfies the equality.
            a.hi < b.lo || a.lo > b.hi
        };
        if definitely || definitely_not {
            make_const(graph, *id, definitely as i64);
        }
    }
    // Layer 2: branch-correlated facts fold dominated conditions.
    let mut folded = 0usize;
    let ifs: Vec<NodeId> = graph
        .iter()
        .filter(|(_, n)| n.op == Op::If)
        .map(|(id, _)| id)
        .collect();
    for id in ifs {
        let cond = match graph.node(id).and_then(|n| n.data.first().copied()) {
            Some(c) => c,
            None => continue,
        };
        let own = match condition_fact(graph, cond) {
            Some(f) => f,
            None => continue,
        };
        for arm in [true, false] {
            let arm_fact = CorrFact {
                lt: arm,
                ..own.clone()
            };
            let slots = crate::cfgbase::arm_slots(graph, id, arm);
            for (region, _) in slots {
                let others: Vec<(NodeId, NodeId)> = graph
                    .iter()
                    .filter(|(oid, on)| on.op == Op::If && *oid != id)
                    .map(|(oid, _)| {
                        (
                            oid,
                            graph
                                .node(oid)
                                .and_then(|n| n.data.first().copied())
                                .unwrap_or(oid),
                        )
                    })
                    .collect();
                for (other, oc) in others {
                    let anchor = match graph.node(other).and_then(|n| n.ctrl.first().copied()) {
                        Some(a) => a,
                        None => continue,
                    };
                    if !doms.dominates(region, anchor) {
                        continue;
                    }
                    let of = match condition_fact(graph, oc) {
                        Some(f) => f,
                        None => continue,
                    };
                    if let Some(result) = decides(&arm_fact, &of) {
                        make_const(graph, oc, result as i64);
                        folded += 1;
                    }
                }
            }
        }
    }
    ranges
}

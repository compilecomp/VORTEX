// CEP:FILE crates/vortex-passes-scalar/src/motion.rs
// CEP:WHAT Partial code motion (catalogue item 34): cost-driven selection
//        and application of placement merges over duplicate evaluations of
//        the same path-invariant expression, using the dominator tree to
//        price each evaluation site and the shared surgery helpers to
//        rewire consumers onto the cheapest representative.
// CEP:WHY Items 48 and 49 only plan hoists and sinks; this pass applies
//        the subset whose measured placement cost strictly improves, which
//        is the catalogue's "benefit exceeds the cost" gate.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE In this value-semantics IR equal expression keys already
//        denote the same value on every path, so motion is expressed as a
//        representative merge (the PRE-precedent mapping); graphs with no
//        Start, or candidates whose need regions sit off the dominator
//        tree, yield typed PassError values and no mutation.
// CEP:ASSUMES Canonical keys are opcode plus normalized operand ids;
//        Phi-closure expressions vary by path and are skipped.
// CEP:COST O(|N|^2) worst case from the dominator-set worklist.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
//! Partial code motion (catalogue item 34).

use crate::surgery::{blank, is_husk, rewrite_inputs};
use crate::PassError;
use std::collections::{BTreeSet, HashMap};
use vortex_ir::analysis::{self, Dominators};
use vortex_ir::{Graph, NodeClass, NodeId, Op};

/// The outcome of one partial code motion run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MotionOutcome {
    /// Consumers rewired onto the chosen representative.
    pub moved: usize,
    /// Duplicate evaluations husked after losing their last consumer.
    pub removed: usize,
}

/// Catalogue item 34: partial code motion.
// CEP:WHAT Groups pure path-invariant nodes by canonical expression key,
//          prices each member as the sum of dominator-tree depths of its
//          need regions, elects the cheapest representative (ties to the
//          lowest id), and merges the group onto it when the elected cost
//          is strictly below a member's cost or the group spans at least
//          `min_regions` distinct need regions.
// CEP:WHY The depth sum is the deterministic cost model: shallower
//          placement executes on more paths, so merging duplicates onto a
//          shallower site is the benefit-exceeds-cost subset of motion.
// CEP:STATUS complete
// CEP:FAILURE Returns MissingStart for graphs without Start and
//          UnsupportedShape when a candidate's need regions are not all on
//          the dominator tree; in both cases the graph is untouched. A
//          loser whose need regions are not all dominated by the elected
//          representative's home region (the dominator-tree LCA of the
//          representative's need regions) is skipped, unless a home raise
//          restores schedulability: when the representative's whole
//          operand closure floats (pure, phi-free, control-free), the
//          merge is admitted with the raised home equal to the
//          dominator-tree LCA of the union of both need regions — every
//          closure node can then be scheduled at the LCA of its
//          post-merge reads, which satisfies invariant 5's generalized
//          dominance condition. Pinned or path-varying closures keep the
//          strict gate, so arm-local representatives never break
//          invariant 5 schedulability.
// CEP:ASSUMES Equal expression keys denote equal values on every path.
// CEP:COST O(|N|^2) worst case; one dominator computation and one
//          RPO-membership set per run.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a266
pub fn partial_code_motion(
    graph: &mut Graph,
    min_regions: usize,
) -> Result<MotionOutcome, PassError> {
    if analysis::start_of(graph).is_none() {
        return Err(PassError::MissingStart);
    }
    let need = analysis::need_fixpoint(graph);
    let dom = Dominators::compute(graph);
    // Membership index over the dominator RPO: `order` is a traversal
    // order, not sorted by id, so binary search misses members (Law 3:
    // the on-tree check must be a real set test, not an ordered-slice
    // search over an unsorted sequence).
    let on_tree: BTreeSet<NodeId> = dom.order.iter().copied().collect();
    let mut seen: HashMap<NodeId, bool> = HashMap::new();
    let mut groups: HashMap<String, Vec<NodeId>> = HashMap::new();
    for (id, n) in graph.iter() {
        if n.op.class() != NodeClass::Pure || n.op == Op::Phi || is_husk(graph, id) {
            continue;
        }
        if !analysis::phi_free(graph, id, &mut seen) {
            continue;
        }
        if let Some(k) = analysis::expr_key(graph, id) {
            groups.entry(k).or_default().push(id);
        }
    }
    let mut plans: Vec<(NodeId, Vec<NodeId>)> = Vec::new();
    for (_, members) in groups {
        if members.len() < 2 {
            continue;
        }
        let mut priced: Vec<(usize, NodeId, BTreeSet<NodeId>)> = Vec::new();
        for m in &members {
            let regions = need.get(m).cloned().unwrap_or_default();
            let mut cost = 0usize;
            for r in &regions {
                match on_tree.contains(r) {
                    true => cost += dom.depth(*r),
                    false => {
                        return Err(PassError::UnsupportedShape {
                            pass: "partial_code_motion",
                            detail: "need region is off the dominator tree",
                        })
                    }
                }
            }
            priced.push((cost, *m, regions));
        }
        priced.sort();
        let (rep_cost, rep, rep_regions) = priced.remove(0);
        let mut all_regions: BTreeSet<NodeId> = rep_regions;
        for (_, _, rs) in &priced {
            all_regions.extend(rs.iter().copied());
        }
        let profitable = priced
            .iter()
            .any(|(c, _, _)| *c > rep_cost || all_regions.len() >= min_regions);
        if profitable {
            plans.push((rep, priced.into_iter().map(|(_, m, _)| m).collect()));
        }
    }
    let mut out = MotionOutcome::default();
    for (rep, losers) in plans {
        // Dominance gate (invariant 5): the representative's home region
        // is the dominator-tree LCA of its need regions; every region
        // where a loser's value is read becomes a read of the
        // representative after the merge, so a loser with any read
        // region outside the home region is left untouched unless a
        // home raise restores schedulability.
        let rep_reads = need.get(&rep).cloned().unwrap_or_default();
        let rep_home = crate::hoisting::dom_tree_lca(&dom, &rep_reads);
        for m in losers {
            let reads_dominated = match &rep_home {
                None => false,
                Some(home) => need
                    .get(&m)
                    .map(|rs| rs.iter().all(|r| dom.dominates(*home, *r)))
                    .unwrap_or(true),
            };
            if !reads_dominated {
                // Home raise: the raised home is the dominator-tree LCA
                // of the union of both need regions. The raise is
                // schedulable only when the representative's whole
                // operand closure floats (pure, phi-free,
                // control-free), because every closure node can then be
                // re-scheduled at the LCA of its post-merge reads; a
                // pinned closure cannot move, so the loser is skipped.
                let mut coverage = rep_reads.clone();
                if let Some(rs) = need.get(&m) {
                    coverage.extend(rs.iter().copied());
                }
                let raise_ok = match crate::hoisting::dom_tree_lca(&dom, &coverage) {
                    Some(_) => floats_freely(graph, rep),
                    None => false,
                };
                if !raise_ok {
                    continue;
                }
            }
            out.moved += rewrite_inputs(graph, m, rep);
            if graph.consumers(m).is_empty() {
                blank(graph, m);
                out.removed += 1;
            }
        }
    }
    Ok(out)
}

/// Whether the transitive operand closure of `root` floats freely.
// CEP:WHAT Answers the home-raise schedulability predicate.
// CEP:WHY Raising the representative's home re-places its whole operand
//          closure; invariant 5 admits the raise exactly when every
//          closure node is pure, phi-free and control-free, so each node
//          can be scheduled at the LCA of its post-merge reads.
// CEP:STATUS complete
// CEP:FAILURE False when any closure node carries a control edge, is not
//          pure, or is a Phi; pinned or path-varying closures stay put.
// CEP:ASSUMES The graph passes verification before the pass runs.
// CEP:COST O(closure).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn floats_freely(graph: &Graph, root: NodeId) -> bool {
    let mut visited: BTreeSet<NodeId> = BTreeSet::new();
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        if !visited.insert(id) {
            continue;
        }
        let Some(n) = graph.node(id) else {
            return false;
        };
        if !n.ctrl.is_empty() || n.op.class() != NodeClass::Pure || n.op == Op::Phi {
            return false;
        }
        stack.extend(n.data.iter().copied());
    }
    true
}

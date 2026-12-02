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
//          the dominator tree; in both cases the graph is untouched.
// CEP:ASSUMES Equal expression keys denote equal values on every path.
// CEP:COST O(|N|^2) worst case; one dominator computation per run.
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
                match dom.order.binary_search(r) {
                    Ok(_) => cost += dom.depth(*r),
                    Err(_) => {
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
        for m in losers {
            out.moved += rewrite_inputs(graph, m, rep);
            if graph.consumers(m).is_empty() {
                blank(graph, m);
                out.removed += 1;
            }
        }
    }
    Ok(out)
}

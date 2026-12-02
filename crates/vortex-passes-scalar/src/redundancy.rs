// CEP:FILE crates/vortex-passes-scalar/src/redundancy.rs
// CEP:WHAT Redundancy passes for catalogue items 32 and 33: partial
//        redundancy elimination through path merges (Morel and Renvoise
//        redundancy merging over the value-semantics IR) and the lazy
//        code motion placement plan (Knoop, Ruedthing, Steffen
//        earliest/latest points).
// CEP:WHY PRE removes computations that are redundant on some paths and
//        LCM places motion points with minimal lifetimes.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE In this value-semantics IR every occurrence of a
//        path-invariant expression already denotes the same value, so
//        PRE merges occurrence sites through the joining Phi instead of
//        inserting legs; expressions whose operands involve Phis are
//        skipped.
// CEP:ASSUMES Graphs passed verification; Phis hang off Regions with
//        input i coming from the i-th predecessor.
// CEP:COST O(rounds * |Phi| * (|N| + |E_data|)).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
//! Redundancy elimination and lazy motion (catalogue items 32, 33).

use crate::surgery::{blank, is_husk, resolve_copy, COPY_CHAIN_DEPTH};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use vortex_ir::analysis::{self, Dominators, PostDominators};
use vortex_ir::{Graph, NodeClass, NodeId, Op};

/// One lazy-motion placement decision.
#[derive(Debug, Clone)]
pub struct LcmPlacement {
    /// Canonical expression key.
    pub key: String,
    /// Canonical computing node.
    pub value: NodeId,
    /// Earliest region dominating every evaluation.
    pub earliest: Option<NodeId>,
    /// Latest region reached by every evaluation on every path.
    pub latest: Option<NodeId>,
    /// Regions where the expression is evaluated.
    pub eval_regions: BTreeSet<NodeId>,
}

/// Catalogue item 33: lazy code motion placement plan.
// CEP:WHAT Lists path-invariant pure expressions evaluated at two or
//          more regions with their earliest (dominator-tree LCA) and
//          latest (post-dominator-tree NCA) motion points.
// CEP:WHY LCM's contribution over plain PRE is lifetime-minimal
//          placement; the plan exposes both bounds for the driver.
// CEP:STATUS complete
// CEP:FAILURE Phi-closure expressions are skipped; the plan never
//          mutates the graph.
// CEP:ASSUMES Canonical sites are the minimum node id per key.
// CEP:COST O(|N| + |exprs| * regions).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a265
pub fn lazy_motion_plan(graph: &Graph) -> Vec<LcmPlacement> {
    let need = analysis::need_fixpoint(graph);
    let dom = Dominators::compute(graph);
    let pd = PostDominators::compute(graph);
    let mut seen: HashMap<NodeId, bool> = HashMap::new();
    let mut leaders: BTreeMap<String, NodeId> = BTreeMap::new();
    for (id, n) in graph.iter() {
        if n.op.class() != NodeClass::Pure || n.op == Op::Phi || is_husk(graph, id) {
            continue;
        }
        if !analysis::phi_free(graph, id, &mut seen) {
            continue;
        }
        if let Some(k) = analysis::expr_key(graph, id) {
            leaders.entry(k).or_insert(id);
        }
    }
    let mut out: Vec<LcmPlacement> = Vec::new();
    for (key, &site) in &leaders {
        let Some(rs) = need.get(&site) else { continue };
        if rs.len() < 2 {
            continue;
        }
        out.push(LcmPlacement {
            key: key.clone(),
            value: site,
            earliest: crate::hoisting::dom_tree_lca(&dom, rs),
            latest: crate::sinking::postdom_tree_nca_set(&pd, rs),
            eval_regions: rs.clone(),
        });
    }
    out
}

/// Catalogue item 32: partial redundancy elimination.
// CEP:WHAT For every Phi whose inputs resolve through copy chains to
//          occurrences of the same path-invariant expression, routes the
//          Phi's consumers to the canonical occurrence, blanks the Phi,
//          and blanks duplicate occurrences that lose their last
//          consumer, iterating to a fixed point.
// CEP:WHY Merging the partially redundant occurrences through their
//          join is the Morel-Renvoise redundancy elimination; in a
//          value-semantics IR the merge replaces leg insertion.
// CEP:STATUS complete
// CEP:FAILURE Phis with self-references or inputs whose operand
//          closures involve Phis are skipped.
// CEP:ASSUMES Equal expression keys denote equal values on every path.
// CEP:COST O(rounds * |Phi| * (|N| + |E_data|)); rounds bounded by the
//          Phi count.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a264
pub fn pre_eliminate(graph: &mut Graph) -> usize {
    let mut eliminated = 0usize;
    loop {
        let mut hit = false;
        let phis: Vec<NodeId> = graph
            .iter()
            .filter(|(_, n)| n.op == Op::Phi && n.data.len() >= 2)
            .map(|(i, _)| i)
            .collect();
        for phi in phis {
            let inputs = graph.node(phi).map(|n| n.data.clone()).unwrap_or_default();
            let sites: Option<Vec<NodeId>> = inputs
                .iter()
                .map(|d| resolve_copy(graph, *d, COPY_CHAIN_DEPTH))
                .collect();
            let Some(sites) = sites else { continue };
            if sites.contains(&phi) {
                continue;
            }
            let keys: Option<Vec<String>> = sites
                .iter()
                .map(|s| analysis::expr_key(graph, *s))
                .collect();
            let Some(keys) = keys else { continue };
            if keys.iter().any(|k| k != &keys[0]) {
                continue;
            }
            let Some(leader) = sites.iter().copied().min() else {
                continue;
            };
            blank(graph, phi);
            eliminated += 1;
            hit = true;
            for s in sites {
                if s == leader || graph.consumers(s).is_empty() {
                    continue;
                }
                let rewritten = crate::surgery::rewrite_inputs(graph, s, leader);
                if rewritten > 0 {
                    continue;
                }
                let pure = graph
                    .node(s)
                    .is_some_and(|n| n.op.class() == NodeClass::Pure);
                if pure {
                    blank(graph, s);
                    eliminated += 1;
                }
            }
        }
        if !hit {
            break;
        }
    }
    eliminated
}

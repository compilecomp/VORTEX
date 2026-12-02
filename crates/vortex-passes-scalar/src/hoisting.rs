// CEP:FILE crates/vortex-passes-scalar/src/hoisting.rs
// CEP:WHAT Hoisting plans for catalogue item 49: for every path-invariant
//        pure expression, the earliest region that dominates all of its
//        evaluation regions (the dominator-tree lowest common ancestor).
// CEP:WHY Partial hoisting needs a profitable earliest point; the
//        placement decision is consumed by partial code motion.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Expressions whose closure holds a Phi are skipped; the
//        plan never mutates the graph.
// CEP:ASSUMES Need regions are control nodes.
// CEP:COST O(|N| + |exprs| * regions).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
//! Hoisting plans (catalogue item 49).

use crate::surgery::is_husk;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use vortex_ir::analysis::{self, Dominators};
use vortex_ir::{Graph, NodeClass, NodeId, Op};

/// Earliest profitable placement plan for one path-invariant expression.
#[derive(Debug, Clone)]
pub struct HoistCandidate {
    /// Canonical computing node of the expression.
    pub value: NodeId,
    /// Canonical expression key.
    pub key: String,
    /// Regions where the expression is evaluated (needed).
    pub eval_regions: BTreeSet<NodeId>,
    /// Earliest region dominating every evaluation (the hoist target).
    pub earliest: Option<NodeId>,
}

/// The nearest common ancestor of two dominator-tree nodes.
// CEP:WHAT Answers the dominator-tree NCA query.
// CEP:WHY Earliest-point placement folds regions pairwise through it.
// CEP:STATUS complete
// CEP:FAILURE None when either node is unreachable.
// CEP:ASSUMES None.
// CEP:COST O(tree depth).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub(crate) fn dom_tree_nca(dom: &Dominators, a: NodeId, b: NodeId) -> Option<NodeId> {
    let mut anc: BTreeSet<NodeId> = BTreeSet::new();
    let mut cur = a;
    loop {
        anc.insert(cur);
        match dom.idom.get(&cur) {
            Some(p) => cur = *p,
            None => break,
        }
    }
    let mut cur = b;
    loop {
        if anc.contains(&cur) {
            return Some(cur);
        }
        match dom.idom.get(&cur) {
            Some(p) => cur = *p,
            None => return None,
        }
    }
}

/// The lowest common ancestor of a region set in the dominator tree.
// CEP:WHAT Folds the pairwise NCA over a region set.
// CEP:WHY The hoist target is the LCA of all evaluation regions.
// CEP:STATUS complete
// CEP:FAILURE None when any member is unreachable.
// CEP:ASSUMES None.
// CEP:COST O(|regions| * tree depth).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub(crate) fn dom_tree_lca(
    dom: &Dominators,
    regions: &BTreeSet<NodeId>,
) -> Option<NodeId> {
    let mut acc: Option<NodeId> = None;
    for r in regions {
        acc = Some(match acc {
            None => *r,
            Some(a) => dom_tree_nca(dom, a, *r)?,
        });
    }
    acc
}

/// Catalogue item 49: partial hoisting candidates.
// CEP:WHAT Lists path-invariant pure expressions evaluated at two or
//          more regions together with the earliest region dominating
//          every evaluation site.
// CEP:WHY Hoisting to the earliest point replaces per-region
//          evaluations with one; partial code motion applies the
//          profitable subset.
// CEP:STATUS complete
// CEP:FAILURE Phi-closure expressions and husks are skipped; the plan
//          never mutates the graph.
// CEP:ASSUMES Canonical sites are the minimum node id per key.
// CEP:COST O(|N| + |exprs| * regions).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a278
pub fn hoist_candidates(graph: &Graph) -> Vec<HoistCandidate> {
    let need = analysis::need_fixpoint(graph);
    let dom = Dominators::compute(graph);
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
    let mut out: Vec<HoistCandidate> = Vec::new();
    for (key, &site) in &leaders {
        let Some(rs) = need.get(&site) else { continue };
        if rs.len() < 2 {
            continue;
        }
        out.push(HoistCandidate {
            value: site,
            key: key.clone(),
            eval_regions: rs.clone(),
            earliest: dom_tree_lca(&dom, rs),
        });
    }
    out
}

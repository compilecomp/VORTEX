// CEP:FILE crates/vortex-passes-scalar/src/sinking.rs
// CEP:WHAT Sinking plans for catalogue item 48: for every path-invariant
//        pure value not feeding a Phi, the latest region that reaches
//        all of its evaluation regions on every path (the post-dominator
//        tree common ancestor of the need set).
// CEP:WHY Partial sinking delays computation to its latest profitable
//        point; the placement decision feeds the scheduling backend.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Phi-fed values and Phi-closure expressions are skipped;
//        the plan never mutates the graph.
// CEP:ASSUMES Need regions are control nodes that reach an exit.
// CEP:COST O(|N| + |values| * regions).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
//! Sinking plans (catalogue item 48).

use crate::surgery::is_husk;
use std::collections::{BTreeSet, HashMap};
use vortex_ir::analysis::{self, Dominators, PostDominators};
use vortex_ir::{Graph, NodeClass, NodeId, Op};

/// Latest profitable placement plan for one path-invariant value.
#[derive(Debug, Clone)]
pub struct SinkCandidate {
    /// The value node.
    pub value: NodeId,
    /// Regions where the value is needed.
    pub eval_regions: BTreeSet<NodeId>,
    /// Earliest region dominating every evaluation.
    pub earliest: Option<NodeId>,
    /// Latest region reached by every evaluation on every path.
    pub latest: Option<NodeId>,
}

/// The nearest common ancestor of two post-dominator-tree nodes.
// CEP:WHAT Answers the post-dominator-tree NCA query.
// CEP:WHY Latest-point placement folds regions pairwise through it.
// CEP:STATUS complete
// CEP:FAILURE None when either node is off the tree.
// CEP:ASSUMES None.
// CEP:COST O(tree depth).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub(crate) fn postdom_tree_nca(
    pd: &PostDominators,
    a: NodeId,
    b: NodeId,
) -> Option<NodeId> {
    let mut anc: BTreeSet<NodeId> = BTreeSet::new();
    let mut cur = a;
    loop {
        anc.insert(cur);
        match pd.pidom.get(&cur) {
            Some(p) if *p != cur => cur = *p,
            _ => break,
        }
    }
    let mut cur = b;
    loop {
        if anc.contains(&cur) {
            return Some(cur);
        }
        match pd.pidom.get(&cur) {
            Some(p) if *p != cur => cur = *p,
            _ => return None,
        }
    }
}

/// The common ancestor of a region set in the post-dominator tree.
// CEP:WHAT Folds the pairwise post-dominator NCA over a region set.
// CEP:WHY The sink target is the latest point covering all uses.
// CEP:STATUS complete
// CEP:FAILURE None when any member is off the tree.
// CEP:ASSUMES None.
// CEP:COST O(|regions| * tree depth).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub(crate) fn postdom_tree_nca_set(
    pd: &PostDominators,
    regions: &BTreeSet<NodeId>,
) -> Option<NodeId> {
    let mut acc: Option<NodeId> = None;
    for r in regions {
        acc = Some(match acc {
            None => *r,
            Some(a) => postdom_tree_nca(pd, a, *r)?,
        });
    }
    acc
}

/// Catalogue item 48: partial sinking candidates.
// CEP:WHAT Lists path-invariant pure values not feeding a Phi whose
//          latest post-dominator placement point differs from their
//          earliest dominator placement point.
// CEP:WHY A differing latest point means placement, and therefore
//          execution, can be delayed along some paths.
// CEP:STATUS complete
// CEP:FAILURE Phi-fed values, Phi-closure expressions, husks, and
//          values with fewer than two need regions are skipped.
// CEP:ASSUMES Need regions reach an exit so they sit on the pdom tree.
// CEP:COST O(|N| + |values| * regions).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a277
pub fn sink_candidates(graph: &Graph) -> Vec<SinkCandidate> {
    let need = analysis::need_fixpoint(graph);
    let dom = Dominators::compute(graph);
    let pd = PostDominators::compute(graph);
    let mut phi_fed: BTreeSet<NodeId> = BTreeSet::new();
    for (_, n) in graph.iter() {
        if matches!(n.op, Op::Phi | Op::StatePhi) {
            phi_fed.extend(n.data.iter().copied());
        }
    }
    let mut seen: HashMap<NodeId, bool> = HashMap::new();
    let mut out: Vec<SinkCandidate> = Vec::new();
    for (id, n) in graph.iter() {
        if n.op.class() != NodeClass::Pure || n.op == Op::Phi || is_husk(graph, id) {
            continue;
        }
        if phi_fed.contains(&id) || !analysis::phi_free(graph, id, &mut seen) {
            continue;
        }
        let Some(rs) = need.get(&id) else { continue };
        if rs.len() < 2 {
            continue;
        }
        let earliest = crate::hoisting::dom_tree_lca(&dom, rs);
        let latest = postdom_tree_nca_set(&pd, rs);
        if earliest.is_none() || latest == earliest {
            continue;
        }
        out.push(SinkCandidate {
            value: id,
            eval_regions: rs.clone(),
            earliest,
            latest,
        });
    }
    out
}

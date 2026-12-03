// CEP:FILE crates/vortex-ir/src/gvn.rs
// CEP:WHAT Global value numbering over pure nodes: hash-consed detection
//        of equivalent computations and input rewriting to leaders
//        (optimization catalog item 25).
// CEP:WHY GVN is the workhorse redundancy elimination; it operates only
//        on pure nodes so effect ordering is untouched.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE The pass never rewrites effectful nodes; replacement counts
//        are exact; a duplicate is rewritten to its leader only when the
//        leader's home region (the dominator-tree LCA of the leader's
//        need regions) dominates every region where the duplicate is
//        read, or the duplicate has no anchored reads, so arm-local
//        leaders never break invariant 5 schedulability.
// CEP:ASSUMES The graph passes verification before the pass runs; need
//        regions are control nodes.
// CEP:COST O(|N|^2) worst case from the dominator computation; O(|N|)
//        expected for the hashing core.
// CEP:EVIDENCE cargo test -p vortex-ir
//! Global value numbering over pure nodes.

use crate::analysis::{self, Dominators};
use crate::graph::{Graph, NodeClass, NodeId, Op};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Applies GVN; returns the number of nodes whose inputs were rewritten to
/// leaders. Pure duplicates keep their arena slots (DCE reclaims them).
// CEP:WHAT Runs GVN over the graph.
// CEP:WHY Catalog item 25: prove expression equivalence across blocks.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the pass is total over any graph. Duplicates
//          whose leader does not dominate their read regions stay
//          untouched (conservative missed CSE, never unsound reroutes).
// CEP:ASSUMES Pure-node equivalence is syntactic (opcode plus normalized
//          commutative input order plus constants); the graph was
//          verified, so the leader is schedulable at its home region.
// CEP:COST O(|N|^2) worst case from the dominator computation; O(|N|)
//          expected for the hashing core.
// CEP:EVIDENCE cargo test -p vortex-ir
// CEP:ID: IR-a01
pub fn gvn(graph: &mut Graph) -> usize {
    // Per-run analyses: the dominance gate below is a runtime check over
    // them, recomputed on nothing (Law 3: no comment-only invariant).
    let need = analysis::need_fixpoint(graph);
    let dom = Dominators::compute(graph);
    let mut leaders: HashMap<String, NodeId> = HashMap::new();
    let mut rewrite: HashMap<NodeId, NodeId> = HashMap::new();
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        let n = match graph.node(id) {
            Some(n) => n,
            None => continue,
        };
        if n.op.class() != NodeClass::Pure {
            continue;
        }
        let mut inputs: Vec<usize> = n
            .data
            .iter()
            .map(|d| rewrite.get(d).copied().unwrap_or(*d).0)
            .collect();
        if matches!(
            n.op,
            Op::IAdd | Op::IMul | Op::IAnd | Op::IOr | Op::IXor | Op::Eq
        ) {
            inputs.sort();
        }
        let key = format!("{:?}:{:?}", n.op, inputs);
        match leaders.get(&key).copied() {
            Some(leader) if leader != id => {
                if leader_home_dominates(&need, &dom, leader, id) {
                    rewrite.insert(id, leader);
                }
            }
            _ => {
                leaders.insert(key, id);
            }
        }
    }
    let replaced = rewrite.len();
    if !rewrite.is_empty() {
        let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
        for id in ids {
            let n = match graph.node_mut(id) {
                Some(n) => n,
                None => continue,
            };
            for d in n.data.iter_mut() {
                if let Some(l) = rewrite.get(d) {
                    *d = *l;
                }
            }
        }
    }
    replaced
}

/// Whether the leader's home region dominates every region where the
/// duplicate is read.
// CEP:WHAT Answers the GVN reroute-legality predicate.
// CEP:WHY Rewriting a duplicate to its leader moves reads to the leader's
//          definition point; invariant 5 requires dominance there.
// CEP:STATUS complete
// CEP:FAILURE False when the leader has no anchored reads or its home
//          region cannot be placed; true only for dominating leaders or
//          duplicates with no reads at all.
// CEP:ASSUMES Need regions are control nodes on the dominator tree.
// CEP:COST O(|reads| * tree depth).
// CEP:EVIDENCE cargo test -p vortex-ir
fn leader_home_dominates(
    need: &BTreeMap<NodeId, BTreeSet<NodeId>>,
    dom: &Dominators,
    leader: NodeId,
    dup: NodeId,
) -> bool {
    let Some(dup_reads) = need.get(&dup).filter(|rs| !rs.is_empty()) else {
        // A duplicate with no anchored reads is unconstrained: nothing
        // observably reads it, so the reroute cannot break scheduling.
        return true;
    };
    let Some(leader_reads) = need.get(&leader) else {
        return false;
    };
    let Some(home) = dom_tree_lca(dom, leader_reads) else {
        return false;
    };
    dup_reads.iter().all(|r| dom.dominates(home, *r))
}

/// The nearest common ancestor of two dominator-tree nodes.
// CEP:WHAT Answers the dominator-tree NCA query.
// CEP:WHY The leader's home region folds pairwise NCAs over its reads.
// CEP:STATUS complete
// CEP:FAILURE None when either node is unreachable.
// CEP:ASSUMES None.
// CEP:COST O(tree depth).
// CEP:EVIDENCE cargo test -p vortex-ir
fn dom_tree_nca(dom: &Dominators, a: NodeId, b: NodeId) -> Option<NodeId> {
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
        cur = *dom.idom.get(&cur)?;
    }
}

/// The lowest common ancestor of a region set in the dominator tree.
// CEP:WHAT Folds the pairwise NCA over a region set.
// CEP:WHY The leader's home region is the LCA of its need regions.
// CEP:STATUS complete
// CEP:FAILURE None when any member is unreachable (or the set is empty).
// CEP:ASSUMES None.
// CEP:COST O(|regions| * tree depth).
// CEP:EVIDENCE cargo test -p vortex-ir
fn dom_tree_lca(dom: &Dominators, regions: &BTreeSet<NodeId>) -> Option<NodeId> {
    let mut acc: Option<NodeId> = None;
    for r in regions {
        acc = Some(match acc {
            None => *r,
            Some(a) => dom_tree_nca(dom, a, *r)?,
        });
    }
    acc
}

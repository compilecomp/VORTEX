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
//        input i coming from the i-th predecessor; the leader's operand
//        closure is Phi-free, so placing it at the LCA of its need
//        regions keeps its operands valid.
// CEP:COST O(rounds * (|N|^2 dominators + |Phi| * (|N| + |E_data|)));
//        rounds bounded by the Phi count.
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
//          Phi's consumers and the losing occurrences' consumers to the
//          canonical occurrence, blanks the Phi and the drained
//          occurrences, and iterates to a fixed point.
// CEP:WHY Merging the partially redundant occurrences through their
//          join is the Morel-Renvoise redundancy elimination; in a
//          value-semantics IR the merge replaces leg insertion.
// CEP:STATUS complete
// CEP:FAILURE Phis with self-references, sites whose operand closures
//          involve Phis, or a leader whose operand closure reaches the
//          Phi being drained are skipped; a Phi is eliminated only when
//          the leader's home region (the dominator-tree LCA of its need
//          regions) dominates every region that will read the leader
//          after the reroute, so arm-local leaders never break
//          invariant 5 schedulability.
// CEP:ASSUMES Equal expression keys denote equal values on every path.
// CEP:COST O(rounds * (|N|^2 dominators + |Phi| * (|N| + |E_data|)));
//          rounds bounded by the Phi count.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a264
pub fn pre_eliminate(graph: &mut Graph) -> usize {
    let mut eliminated = 0usize;
    loop {
        let mut hit = false;
        // Per-round analyses: the reroute below invalidates both, so they
        // are recomputed each round (Law 3: the dominance gate is a real
        // runtime check, not a comment).
        let need = analysis::need_fixpoint(graph);
        let dom = Dominators::compute(graph);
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
            // Cycle guard: the leader's operand closure must not reach the
            // Phi being drained, or blanking the Phi would leave a husk
            // inside the leader's operands and the reroute would loop.
            let mut leader_hits_phi = false;
            for s in &sites {
                if closure_hits(graph, *s, phi, 4 * COPY_CHAIN_DEPTH) {
                    leader_hits_phi = true;
                    break;
                }
            }
            if leader_hits_phi {
                continue;
            }
            // Path-invariance gate: a site whose operands involve a Phi
            // varies by path and must not anchor a global reroute.
            let mut seen: HashMap<NodeId, bool> = HashMap::new();
            if sites
                .iter()
                .any(|s| !analysis::phi_free(graph, *s, &mut seen))
            {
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
            // Dominance gate (invariant 5): the leader's home region is
            // the dominator-tree LCA of its current need regions; after
            // the reroute the leader is also read wherever the Phi and
            // the losing sites were read, and the home region must
            // dominate all of those too. Arm-local leaders fail the test
            // and the Phi is left untouched.
            let Some(leader_reads) = need.get(&leader).filter(|rs| !rs.is_empty()) else {
                continue;
            };
            let Some(home) = crate::hoisting::dom_tree_lca(&dom, leader_reads) else {
                continue;
            };
            let mut coverage: BTreeSet<NodeId> = need.get(&phi).cloned().unwrap_or_default();
            for s in &sites {
                if *s != leader {
                    if let Some(rs) = need.get(s) {
                        coverage.extend(rs.iter().copied());
                    }
                }
            }
            if coverage.iter().any(|r| !dom.dominates(home, *r)) {
                continue;
            }
            crate::surgery::rewrite_inputs(graph, phi, leader);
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

/// Whether `root`'s transitive operand closure reaches `target`.
// CEP:WHAT Depth-bounded operand-closure membership test.
// CEP:WHY PRE must not drain a Phi that anchors the leader's operands.
// CEP:STATUS complete
// CEP:FAILURE False past the depth bound (conservative).
// CEP:ASSUMES Closures are acyclic in verified graphs; the bound stops
//          cycles anyway.
// CEP:COST O(closure) bounded by `depth`.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn closure_hits(graph: &Graph, root: NodeId, target: NodeId, depth: usize) -> bool {
    if depth == 0 {
        return false;
    }
    if root == target {
        return true;
    }
    let Some(n) = graph.node(root) else {
        return false;
    };
    n.data.iter().any(|d| closure_hits(graph, *d, target, depth - 1))
}

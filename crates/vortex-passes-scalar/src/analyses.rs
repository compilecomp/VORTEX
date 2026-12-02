// CEP:FILE crates/vortex-passes-scalar/src/analyses.rs
// CEP:WHAT Crate-side analysis wrappers for catalogue items 35, 36, 42,
//        43, and 44: available expressions, live variables, phi placement
//        over dominance frontiers, post-dominators, and control
//        dependence, all delegating to the shared vortex-ir analyses.
// CEP:WHY The pass families consume one shared analysis implementation;
//        duplicating it would drift.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Analyses are total over any graph; unreachable control
//        nodes are excluded from CFG results by the shared analyses.
// CEP:ASSUMES Graphs passed verification; Phi and StatePhi are merges,
//        not CFG vertices.
// CEP:COST O(|N|^2) worst case per analysis.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
//! Analysis wrappers (catalogue items 35, 36, 42-44).

use std::collections::BTreeSet;
use vortex_ir::analysis::{ControlDependence, Dominators, PostDominators};
use vortex_ir::{Graph, NodeId};

/// Catalogue item 35: available expressions over control regions.
// CEP:WHAT Computes the shared available-expressions analysis.
// CEP:WHY CSE, PRE, and lazy motion consume availability and partial
//          sets; the wrapper pins the single shared implementation.
// CEP:STATUS complete
// CEP:FAILURE Expressions with a Phi in their operand closure are
//          excluded by the shared analysis.
// CEP:ASSUMES None.
// CEP:COST O(rounds * |E_ctrl| * |exprs|).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a267
pub fn available_expressions(
    graph: &Graph,
) -> vortex_ir::analysis::AvailableExpressions {
    vortex_ir::analysis::AvailableExpressions::compute(graph)
}

/// Catalogue item 36: live variable analysis over control regions.
// CEP:WHAT Computes the shared liveness analysis.
// CEP:WHY Live-range splitting, ADCE, coalescing, and forwarding need
//          per-region live sets.
// CEP:STATUS complete
// CEP:FAILURE Values with no anchored uses get empty need sets.
// CEP:ASSUMES Phi inputs correspond to predecessor regions by index.
// CEP:COST O(rounds * (|E_data| + |E_ctrl|)).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a268
pub fn live_variables(graph: &Graph) -> vortex_ir::analysis::Liveness {
    vortex_ir::analysis::Liveness::compute(graph)
}

/// Catalogue item 42: phi placement over iterated dominance frontiers.
// CEP:WHAT Computes the iterated dominance frontier of a definition
//          region set: the classic minimal phi-insertion points.
// CEP:WHY Dominator-tree phi placement is the standard SSA
//          construction the catalogue names for item 42.
// CEP:STATUS complete
// CEP:FAILURE Empty input yields an empty placement.
// CEP:ASSUMES Definition regions are control nodes.
// CEP:COST O(|defs| * frontier size).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a272
pub fn phi_placement(
    graph: &Graph,
    defs: &BTreeSet<NodeId>,
) -> BTreeSet<NodeId> {
    let dom = Dominators::compute(graph);
    let mut work: Vec<NodeId> = defs.iter().copied().collect();
    let mut placed: BTreeSet<NodeId> = BTreeSet::new();
    let mut visited: BTreeSet<NodeId> = defs.clone();
    while let Some(d) = work.pop() {
        for f in dom.frontier.get(&d).into_iter().flatten() {
            if visited.insert(*f) {
                placed.insert(*f);
                work.push(*f);
            }
        }
    }
    placed
}

/// Catalogue item 43: post-dominator tree over the CFG.
// CEP:WHAT Computes the shared post-dominator analysis.
// CEP:WHY Sinking plans and control dependence consume the tree.
// CEP:STATUS complete
// CEP:FAILURE Nodes that reach no exit are excluded.
// CEP:ASSUMES Exits are Return and Stop control nodes.
// CEP:COST O(|N|^2) worst case.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a273
pub fn post_dominators(graph: &Graph) -> PostDominators {
    PostDominators::compute(graph)
}

/// Catalogue item 44: control dependence over the CFG.
// CEP:WHAT Computes the shared FOW control-dependence analysis.
// CEP:WHY SSI construction and motion legality gate on control context.
// CEP:STATUS complete
// CEP:FAILURE Edges whose endpoints are off the pdom tree contribute
//          nothing.
// CEP:ASSUMES None.
// CEP:COST O(|E_ctrl| * tree depth).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a274
pub fn control_dependence(graph: &Graph) -> ControlDependence {
    ControlDependence::compute(graph)
}

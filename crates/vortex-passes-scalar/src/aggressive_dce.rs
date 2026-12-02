// CEP:FILE crates/vortex-passes-scalar/src/aggressive_dce.rs
// CEP:WHAT Aggressive dead code elimination (catalogue item 39): a
//        mark-from-roots sweep over the shared need fixpoint that blanks
//        pure values and dead merges no live root can reach, iterating to
//        a fixed point.
// CEP:WHY Local DCE only removes consumer-free nodes; mark-from-roots
//        also removes nodes whose only consumers are themselves dead,
//        which is the aggressive half of the catalogue item.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Effectful nodes, terminators, branch conditions, and the
//        data inputs of live effectful nodes are never removed; a
//        nonempty graph without Start yields typed PassError::MissingStart
//        and no mutation.
// CEP:ASSUMES Pure nodes with an empty need set denote values no
//        anchored use reads (the shared fixpoint's contract).
// CEP:COST O(rounds * (|N| + |E|)); rounds bounded by the pure-node count.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
//! Aggressive dead code elimination (catalogue item 39).

use crate::surgery::{blank, is_husk};
use crate::PassError;
use std::collections::{BTreeSet, VecDeque};
use vortex_ir::analysis;
use vortex_ir::{Graph, NodeClass, NodeId, Op};

/// The outcome of one aggressive DCE run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AdceResult {
    /// Pure nodes and dead merges husked.
    pub removed: usize,
    /// Mark-sweep rounds executed.
    pub rounds: usize,
}

/// Catalogue item 39: aggressive dead code elimination.
// CEP:WHAT Marks roots (effectful nodes, Start, If conditions, Return and
//          Stop operands, and every value with a nonempty need region),
//          closes liveness over data edges with a worklist, blanks every
//          pure node and Phi outside the live set, and repeats until no
//          node dies; blanking shrinks need sets, so roots shrink too.
// CEP:WHY Iteration is required because a dead merge hides its inputs
//          from the first sweep; the fixed point is the catalogue's
//          iterated DCE with side-effect analysis.
// CEP:STATUS complete
// CEP:FAILURE Returns MissingStart for a nonempty graph without Start;
//          effectful nodes are never blanked.
// CEP:ASSUMES Phi need sets flow through their predecessor regions.
// CEP:COST O(rounds * (|N| + |E|)), rounds <= |Pure| + 1.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a271
pub fn aggressive_dce(graph: &mut Graph) -> Result<AdceResult, PassError> {
    let empty = graph.is_empty();
    if !empty && analysis::start_of(graph).is_none() {
        return Err(PassError::MissingStart);
    }
    let mut out = AdceResult::default();
    loop {
        let need = analysis::need_fixpoint(graph);
        let mut live: BTreeSet<NodeId> = BTreeSet::new();
        let mut consumers: BTreeSet<NodeId> = BTreeSet::new();
        for (id, n) in graph.iter() {
            let root = n.op.class() == NodeClass::Eff
                || matches!(n.op, Op::Start | Op::If | Op::Return | Op::Stop);
            if root {
                live.insert(id);
                consumers.extend(n.data.iter().copied());
            }
        }
        for (v, rs) in &need {
            if !rs.is_empty() {
                live.insert(*v);
            }
        }
        let mut queue: VecDeque<NodeId> = live.union(&consumers).copied().collect();
        while let Some(id) = queue.pop_front() {
            if !live.insert(id) {
                continue;
            }
            if let Some(n) = graph.node(id) {
                queue.extend(n.data.iter().copied());
            }
        }
        let mut removed = 0usize;
        let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
        for id in ids {
            let Some(n) = graph.node(id) else { continue };
            let blankable = n.op.class() == NodeClass::Pure || n.op == Op::Phi;
            if !blankable || is_husk(graph, id) || live.contains(&id) {
                continue;
            }
            blank(graph, id);
            removed += 1;
        }
        out.rounds += 1;
        out.removed += removed;
        if removed == 0 {
            break;
        }
    }
    Ok(out)
}

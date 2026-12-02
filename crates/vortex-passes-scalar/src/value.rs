// CEP:FILE crates/vortex-passes-scalar/src/value.rs
// CEP:WHAT Redundancy passes over pure values: common subexpression
//        elimination and its partial variant (catalogue 8-9), local
//        value numbering with scopes (16-17), reassociation (19), and
//        duplicate condition-code elimination (20).
// CEP:WHY Redundancy removal feeds every downstream lowering step.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Only pure non-Phi nodes merge; effect order is untouched.
// CEP:ASSUMES Expression keys are opcode plus normalized operand ids.
// CEP:COST O(|N|) expected with hashing.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
//! Value redundancy passes (catalogue items 8-9, 16-17, 19-20).

use crate::eval::const_of;
use crate::surgery::{blank, ensure_const_int, is_husk, rewrite_inputs};
use std::collections::{BTreeSet, HashMap};
use vortex_ir::analysis::expr_key;
use vortex_ir::{Graph, NodeClass, NodeId, Op};

/// Strategy switches for CSE and LVN.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CseMode {
    /// Hash-cons the whole pure subgraph (catalogue 8).
    Full,
    /// Merge only cheap-win opcodes (catalogue 9 profitability subset).
    Partial,
    /// Merge only nodes used inside the given regions (catalogue 16/17).
    Scope(BTreeSet<NodeId>),
}

/// The opcode gate shared by CSE modes and flag elimination.
// CEP:WHAT Decides whether an opcode participates in merging.
// CEP:WHY Partial CSE and flag elimination restrict the opcode set.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn gate(mode: &CseMode, op: Op) -> bool {
    match mode {
        CseMode::Full | CseMode::Scope(_) => true,
        CseMode::Partial => matches!(
            op,
            Op::ISub | Op::IXor | Op::IShl | Op::IShr | Op::Eq | Op::Lt | Op::Not
        ),
    }
}

/// Hash-conses pure nodes and rewires duplicates to their leader.
// CEP:WHAT The shared merge engine for CSE, LVN, and flag elimination.
// CEP:WHY All three passes differ only in the node gate.
// CEP:STATUS complete
// CEP:FAILURE Duplicate husks keep their arena slots for compact.
// CEP:ASSUMES Keys are computed before any rewrite in the sweep.
// CEP:COST O(|N|) expected.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a375
fn merge_ops(
    graph: &mut Graph,
    node_gate: impl Fn(&Graph, NodeId) -> bool,
    op_gate: impl Fn(Op) -> bool,
) -> usize {
    let mut leaders: HashMap<String, NodeId> = HashMap::new();
    let mut dups: Vec<(NodeId, NodeId)> = Vec::new();
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        let Some(n) = graph.node(id) else { continue };
        if n.op.class() != NodeClass::Pure || n.op == Op::Phi || is_husk(graph, id) {
            continue;
        }
        if !op_gate(n.op) || !node_gate(graph, id) {
            continue;
        }
        let Some(key) = expr_key(graph, id) else {
            continue;
        };
        match leaders.get(&key).copied() {
            Some(l) if l != id => dups.push((id, l)),
            _ => {
                leaders.insert(key, id);
            }
        }
    }
    let mut merged = 0;
    for (dup, leader) in dups {
        rewrite_inputs(graph, dup, leader);
        blank(graph, dup);
        merged += 1;
    }
    merged
}

/// Catalogue items 8 and 9: common subexpression elimination.
// CEP:WHAT Merges syntactically identical pure computations; Partial
//          restricts to cheap opcodes, Scope restricts to nodes whose
//          need regions intersect the scope (the LVN family).
// CEP:WHY Items 16-17 share this engine behind a scope gate.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Scope mode uses the shared need fixpoint for anchoring.
// CEP:COST O(|N|) expected.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a91
pub fn common_subexpr_elim(graph: &mut Graph, mode: CseMode) -> usize {
    let scope = match &mode {
        CseMode::Scope(s) => Some(s.clone()),
        _ => None,
    };
    let op_gate = |op: Op| gate(&mode, op);
    let node_gate = |g: &Graph, id: NodeId| -> bool {
        match &scope {
            None => true,
            Some(s) => vortex_ir::analysis::need_fixpoint(g)
                .get(&id)
                .is_some_and(|rs| !rs.is_disjoint(s)),
        }
    };
    merge_ops(graph, node_gate, op_gate)
}

/// Catalogue item 19: reassociation.
// CEP:WHAT Canonicalizes commutative operands (constants to the right)
//          and reassociates nested constant chains: (x+c1)+c2 becomes
//          x+(c1+c2) with overflow-checked constants.
// CEP:WHY Canonical forms expose CSE opportunities across blocks.
// CEP:STATUS complete
// CEP:FAILURE Skips reassociation when the constant arithmetic would
//          overflow.
// CEP:ASSUMES Wrapping operand semantics; constants fold exactly.
// CEP:COST O(|N|).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a92
pub fn reassociate(graph: &mut Graph) -> usize {
    let mut applied = 0usize;
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        let plan = {
            let Some(n) = graph.node(id) else { continue };
            if !matches!(n.op, Op::IAdd | Op::IMul) || n.data.len() != 2 || is_husk(graph, id) {
                continue;
            }
            let (a, b) = (n.data[0], n.data[1]);
            let ca = const_of(graph, a);
            let cb = const_of(graph, b);
            if ca.is_some() && cb.is_none() {
                Some((vec![b, a], None))
            } else if let (Some(inner_op), Some(c1), Some(c2)) =
                (graph.node(a).map(|x| x.op), inner_const_of(graph, a), cb)
            {
                if inner_op == n.op {
                    let combined = if n.op == Op::IAdd {
                        c1.checked_add(c2)
                    } else {
                        c1.checked_mul(c2)
                    };
                    combined.and_then(|v| {
                        inner_operand(graph, a).map(|x| (vec![x, n.data[1]], Some(v)))
                    })
                } else {
                    None
                }
            } else {
                None
            }
        };
        if let Some((inputs, newconst)) = plan {
            let ty = graph.node(id).map(|n| n.ty.clone());
            let mut inputs = inputs;
            if let (Some(v), Some(t)) = (newconst, ty) {
                let c = ensure_const_int(graph, t, v);
                inputs[1] = c;
            }
            if let Some(n) = graph.node_mut(id) {
                n.data = inputs;
            }
            applied += 1;
        }
    }
    applied
}

/// The constant operand value of an inner binary node, if either side is constant.
// CEP:WHAT Reads the constant side of a nested operand node.
// CEP:WHY Reassociation matches (x op c1) op c2 through this reader.
// CEP:STATUS complete
// CEP:FAILURE None when neither side is constant or the node is not binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn inner_const_of(graph: &Graph, id: NodeId) -> Option<i64> {
    let n = graph.node(id)?;
    if n.data.len() != 2 {
        return None;
    }
    const_of(graph, n.data[0]).or_else(|| const_of(graph, n.data[1]))
}

/// The non-constant operand of an inner constant-pair node.
// CEP:WHAT Finds the variable side of (x op c1).
// CEP:WHY Reassociation rebuilds the outer node around it.
// CEP:STATUS complete
// CEP:FAILURE None when both sides are constant.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn inner_operand(graph: &Graph, id: NodeId) -> Option<NodeId> {
    let n = graph.node(id)?;
    if n.data.len() < 2 {
        return None;
    }
    if const_of(graph, n.data[0]).is_none() {
        Some(n.data[0])
    } else {
        Some(n.data[1])
    }
}

/// Catalogue item 20: redundant flag (condition-code) elimination.
// CEP:WHAT Deduplicates identical comparison computations, which is the
//          IR-level analogue of removing duplicate condition-code
//          updates: one comparison result feeds every consumer.
// CEP:WHY The IR has no explicit flags; Eq and Lt nodes are the flags.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Comparisons are pure.
// CEP:COST O(|N|) expected.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub fn flag_eliminate(graph: &mut Graph) -> usize {
    merge_ops(graph, |_, _| true, |op| matches!(op, Op::Eq | Op::Lt))
}

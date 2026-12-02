// CEP:FILE crates/vortex-passes-scalar/src/util.rs
// CEP:WHAT Shared internal helpers for the scalar pass family: constant
//        evaluation, copy resolution, blanking, input rewriting, state
//        chain surgery, and constant materialization.
// CEP:WHY Every pass family needs the same elementary graph surgery; a
//        single module keeps the semantics of each surgery identical.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Helpers never touch control structure (ctrl lists) except
//        where a function documents it; blanking keeps the node type.
// CEP:ASSUMES Load.data[0] is the address operand; Store.data[0] is the
//        address and data[1] the value; Identity nodes are copies.
// CEP:COST O(|N|) per rewrite sweep; O(1) helpers otherwise.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
//! Shared internal helpers (crate-private).

use vortex_ir::{Graph, NodeId, Op};

/// Evaluates a pure two-operand integer operation.
// CEP:WHAT Computes the compile-time value of a binary op.
// CEP:WHY Constant folding and SCCP must fold identically.
// CEP:STATUS complete
// CEP:FAILURE None for division and remainder by zero (runtime trap
//        semantics stay observable) and for unknown opcodes.
// CEP:ASSUMES Wrapping arithmetic matches the IR's integer semantics.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub fn eval_binary(op: Op, a: i64, b: i64) -> Option<i64> {
    match op {
        Op::IAdd => Some(a.wrapping_add(b)),
        Op::ISub => Some(a.wrapping_sub(b)),
        Op::IMul => Some(a.wrapping_mul(b)),
        Op::IAnd => Some(a & b),
        Op::IOr => Some(a | b),
        Op::IXor => Some(a ^ b),
        Op::IShl => Some(a.wrapping_shl((b & 63) as u32)),
        Op::IShr => Some(a.wrapping_shr((b & 63) as u32)),
        Op::Eq => Some((a == b) as i64),
        Op::Lt => Some((a < b) as i64),
        Op::IDiv if b != 0 => Some(a.wrapping_div(b)),
        Op::IRem if b != 0 => Some(a.wrapping_rem(b)),
        _ => None,
    }
}

/// Evaluates a pure one-operand operation over constants.
// CEP:WHAT Computes the compile-time value of unary integer ops.
// CEP:WHY Folding and SCCP share the unary rules.
// CEP:STATUS complete
// CEP:FAILURE None for unknown opcodes.
// CEP:ASSUMES Not is bitwise negation.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub fn eval_unary(op: Op, a: i64) -> Option<i64> {
    match op {
        Op::Not => Some(!a),
        _ => None,
    }
}

/// The immediate value of a ConstInt node.
// CEP:WHAT Reads a constant payload.
// CEP:WHY Folding and propagation need operand values.
// CEP:STATUS complete
// CEP:FAILURE None for non-constant nodes.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub fn const_of(graph: &Graph, id: NodeId) -> Option<i64> {
    match graph.node(id).map(|n| n.op) {
        Some(Op::ConstInt(v)) => Some(v),
        _ => None,
    }
}

/// Rewrites every data input equal to `from` into `to`.
// CEP:WHAT Redirects data edges to a replacement node.
// CEP:WHY Value replacement is the common tail of every rewrite pass.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; returns the number of rewritten edges.
// CEP:ASSUMES The replacement denotes the same value.
// CEP:COST O(|N| * inputs).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub fn rewrite_inputs(graph: &mut Graph, from: NodeId, to: NodeId) -> usize {
    let mut n = 0;
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        let Some(node) = graph.node_mut(id) else { continue };
        for d in node.data.iter_mut() {
            if *d == from {
                *d = to;
                n += 1;
            }
        }
    }
    n
}

/// Blanks a node in place: ConstInt(0) with no inputs.
// CEP:WHAT Turns a removed node into an inert husk.
// CEP:WHY The arena has no deletion; husks are reclaimed by compact.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES No consumer still reads the husk's value.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub fn blank(graph: &mut Graph, id: NodeId) {
    if let Some(node) = graph.node_mut(id) {
        node.op = Op::ConstInt(0);
        node.data.clear();
    }
}

/// Whether a node is an inert husk left by blanking.
// CEP:WHAT Detects blanked husks.
// CEP:WHY compact drops husks; passes skip them.
// CEP:STATUS complete
// CEP:FAILURE A legitimate constant zero that lost all consumers also
//        matches; compact only drops consumer-free nodes, so behavior is
//        unchanged either way.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub fn is_husk(graph: &Graph, id: NodeId) -> bool {
    match graph.node(id) {
        Some(n) => n.op == Op::ConstInt(0) && n.data.is_empty(),
        None => false,
    }
}

/// Resolves copy chains: Identity nodes and all-identical Phis.
// CEP:WHAT Follows copy edges to the underlying value.
// CEP:WHY Copy propagation and constant propagation share the resolver.
// CEP:STATUS complete
// CEP:FAILURE None (cycles stop at the depth bound).
// CEP:ASSUMES Identity chains are acyclic up to `depth` steps.
// CEP:COST O(depth).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub fn resolve_copy(graph: &Graph, mut id: NodeId, depth: usize) -> Option<NodeId> {
    for _ in 0..depth {
        let n = graph.node(id)?;
        match n.op {
            Op::Identity if let Some(&s) = n.data.first() => id = s,
            Op::Phi if n.data.len() >= 2 && n.data.iter().all(|d| *d == n.data[0]) => {
                id = n.data[0]
            }
            _ => return Some(id),
        }
    }
    Some(id)
}

/// The state predecessor of a node in one region class.
// CEP:WHAT Reads the class-r state producer of a node.
// CEP:WHY State-chain motion rewires the chain around this edge.
// CEP:STATUS complete
// CEP:FAILURE None when the node has no class-r state input.
// CEP:ASSUMES None.
// CEP:COST O(state inputs).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub fn state_pred(graph: &Graph, id: NodeId, r: u32) -> Option<NodeId> {
    graph
        .node(id)?
        .state
        .iter()
        .find(|(sr, _)| *sr == r)
        .map(|(_, p)| *p)
}

/// The state successors of a node in one region class.
// CEP:WHAT Lists the class-r state consumers of a node.
// CEP:WHY Chain walks and rewiring follow state edges forward.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; empty when the chain ends.
// CEP:ASSUMES None.
// CEP:COST O(|N| * state inputs).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub fn state_succs(graph: &Graph, id: NodeId, r: u32) -> Vec<NodeId> {
    graph
        .iter()
        .filter(|(_, n)| n.state.iter().any(|(sr, p)| *sr == r && *p == id))
        .map(|(i, _)| i)
        .collect()
}

/// Rewires every class-r state consumer of `id` onto `to`.
// CEP:WHAT Splices a node out of its class-r state chain.
// CEP:WHY Dead store removal and load removal bypass nodes this way.
// CEP:STATUS complete
// CEP:FAILURE Returns the number of rewired consumers.
// CEP:ASSUMES `to` dominates the consumers in the state order.
// CEP:COST O(|N| * state inputs).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub fn bypass_state(graph: &mut Graph, id: NodeId, r: u32, to: NodeId) -> usize {
    let mut n = 0;
    let ids: Vec<NodeId> = graph.iter().map(|(i, _)| i).collect();
    for i in ids {
        let Some(node) = graph.node_mut(i) else { continue };
        for (sr, p) in node.state.iter_mut() {
            if *sr == r && *p == id {
                *p = to;
                n += 1;
            }
        }
    }
    n
}

/// Finds or materializes a ConstInt node.
// CEP:WHAT Returns a node holding the constant, creating one if needed.
// CEP:WHY Strength reduction and reassociation need constant operands.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Newly inserted constants inherit `ty`.
// CEP:COST O(|N|) per miss.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub fn ensure_const_int(graph: &mut Graph, ty: vortex_ir::Type, v: i64) -> NodeId {
    let existing: Vec<NodeId> = graph
        .iter()
        .filter(|(_, n)| n.op == Op::ConstInt(v) && n.ty == ty)
        .map(|(id, _)| id)
        .collect();
    if let Some(&id) = existing.first() {
        return id;
    }
    graph.insert(vortex_ir::Node {
        op: Op::ConstInt(v),
        ty,
        data: Vec::new(),
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: vortex_ir::EffectSet::PURE,
        fp: vortex_ir::FpSet::STRICT,
        footprint: 0,
    })
}

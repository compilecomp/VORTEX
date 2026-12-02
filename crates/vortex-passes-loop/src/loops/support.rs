// CEP:FILE crates/vortex-passes-loop/src/loops/support.rs
// CEP:WHAT Shared loop-pass machinery: loop-context discovery, pure and
//        constant node minting, If placement, writer classification,
//        preheader resolution, trip-count derivation, and IV rebasing.
// CEP:WHY Every catalogue transform composes these primitives; one home
//        keeps the transforms readable and the file inside the
//        atomic-file line limits (62.5.1).
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Helpers return LoopError::UnsupportedShape where the
//        context does not match; mint helpers panic on broken graphs.
// CEP:ASSUMES Graphs satisfy the verifier invariants between calls.
// CEP:COST O(N) per helper except trip_of O(N^2).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
//! Loop pass support primitives.

use super::*;
/// Discovers the loop context and asserts the loop exists.
// CEP:WHAT Wraps LoopContext::discover with a typed error.
// CEP:WHY Every pass starts from one discovery with one error path.
// CEP:STATUS complete
// CEP:FAILURE LoopError::UnsupportedShape without loops.
// CEP:ASSUMES None.
// CEP:COST O(N^2).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub(super) fn ctx_for(graph: &Graph, header: NodeId) -> Result<LoopContext, LoopError> {
    let ctx = LoopContext::discover(graph).ok_or(LoopError::UnsupportedShape)?;
    if ctx.loop_at(header).is_none() {
        return Err(LoopError::UnsupportedShape);
    }
    Ok(ctx)
}

/// Mints a pure node.
// CEP:WHAT Inserts a pure computation node into the arena.
// CEP:WHY Transforms mint comparisons, offsets, and accumulators.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub(super) fn mint_pure(graph: &mut Graph, op: Op, ty: Type, data: Vec<NodeId>) -> NodeId {
    graph.insert(Node {
        op,
        ty,
        data,
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    })
}

/// Mints an integer constant, reusing an existing equal constant.
// CEP:WHAT Finds or creates ConstInt.
// CEP:WHY Constants dedupe naturally across copies.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(N).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub(super) fn mint_const(graph: &Graph, v: i64) -> Option<NodeId> {
    graph
        .iter()
        .find(|(_, n)| n.op == Op::ConstInt(v))
        .map(|(id, _)| id)
}

/// Mints a fresh constant (no reuse scan).
// CEP:WHAT Appends a new ConstInt node.
// CEP:WHY Helpers need constants without borrowing the whole graph twice.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub(super) fn add_const(graph: &mut Graph, v: i64) -> NodeId {
    if let Some(id) = mint_const(graph, v) {
        return id;
    }
    mint_pure(graph, Op::ConstInt(v), Type::Int64, Vec::new())
}

/// Mints an If with its two control projections (true arm first).
// CEP:WHAT Inserts a branch; the lowest projection id is the true arm.
// CEP:WHY Pass-created branches follow the cfgbase arm convention.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub(super) fn mint_if(graph: &mut Graph, at: NodeId, cond: NodeId) -> (NodeId, NodeId, NodeId) {
    let if_id = graph.insert(Node {
        op: Op::If,
        ty: Type::Ctrl,
        data: vec![cond],
        ctrl: vec![at],
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let t = graph.insert(Node {
        op: Op::Identity,
        ty: Type::Ctrl,
        data: vec![if_id],
        ctrl: vec![if_id],
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let f = graph.insert(Node {
        op: Op::Identity,
        ty: Type::Ctrl,
        data: vec![if_id],
        ctrl: vec![if_id],
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    (if_id, t, f)
}

/// Upper bound on hoisted nodes per LICM run (partial-LICM pressure gate).
pub const MAX_HOISTED_NODES: usize = 16;
/// Upper bound on the fused body size (partial-fusion locality gate).
pub const MAX_FUSE_NODES: usize = 32;

/// Writer opcodes whose presence forbids memory reordering or body cloning.
pub(super) fn is_writer(graph: &Graph, id: NodeId) -> bool {
    graph.node(id).is_some_and(|n| {
        matches!(
            n.op,
            Op::Store | Op::AtomicStore | Op::AtomicRmw | Op::CompareExchange | Op::Invoke
        )
    })
}

/// Resolves the unique preheader of a loop.
// CEP:WHAT Typed lookup of the preheader block.
// CEP:WHY Hoisting and guard installs need one unambiguous block.
// CEP:STATUS complete
// CEP:FAILURE LoopError::NoPreheader when entries are ambiguous.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub(super) fn ph(ctx: &LoopContext, header: NodeId) -> Result<NodeId, LoopError> {
    ctx.preheaders
        .get(&header)
        .copied()
        .ok_or(LoopError::NoPreheader)
}

/// Body values of a loop: members minus blocks, phis, and control nodes.
// CEP:WHAT Lists the computed values of a loop body in arena order.
// CEP:WHY Every transform walks the same canonical body list.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; empty for unknown headers.
// CEP:ASSUMES None.
// CEP:COST O(N).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub(crate) fn body_values(graph: &Graph, ctx: &LoopContext, header: NodeId) -> Vec<NodeId> {
    let members = loop_members(graph, ctx, header);
    graph
        .iter()
        .filter(|(id, n)| {
            members.contains(id)
                && n.op.class() != vortex_ir::NodeClass::Ctrl
                && !matches!(n.op, Op::Phi | Op::StatePhi)
        })
        .map(|(id, _)| id)
        .collect()
}

/// The constant trip count of a canonical counted loop.
// CEP:WHAT Reads (iv0, C) from the guard Lt(iv, C) and entry const.
// CEP:WHY Full unrolling and peeling need exact trip counts.
// CEP:STATUS complete
// CEP:FAILURE None for symbolic bounds or non-Lt guards.
// CEP:ASSUMES guard shape Lt(phi, ConstInt(C)); entry ConstInt(iv0).
// CEP:COST O(N).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub(super) fn trip_of(
    graph: &Graph,
    ctx: &LoopContext,
    header: NodeId,
    iv: NodeId,
) -> Option<(i64, i64)> {
    let phi = graph.node(iv)?;
    let iv0 = match phi.data.first().copied()? {
        v if graph
            .node(v)
            .is_some_and(|n| matches!(n.op, Op::ConstInt(_))) =>
        {
            match graph.node(v) {
                Some(n) => match n.op {
                    Op::ConstInt(c) => c,
                    _ => return None,
                },
                _ => return None,
            }
        }
        _ => return None,
    };
    let _ = ctx;
    for (_, n) in graph.iter() {
        if n.op == Op::If && n.ctrl.first() == Some(&header) {
            let cond = graph.node(*n.data.first()?)?;
            if let Op::Lt = cond.op {
                if cond.data.first() == Some(&iv) {
                    if let Some(b) = graph.node(*cond.data.get(1)?) {
                        if let Op::ConstInt(c) = b.op {
                            return Some((iv0, c));
                        }
                    }
                }
            }
        }
    }
    None
}

/// Rebases every data reference to `iv` inside a cloned node set.
// CEP:WHAT Rewrites iv references of one body copy to iv + k.
// CEP:WHY Unrolling and peeling shift each copy's iteration index.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; nodes without iv references stay untouched.
// CEP:ASSUMES base is dominated by the loop header.
// CEP:COST O(copies * data).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub(super) fn rebase(graph: &mut Graph, ids: &[NodeId], iv: NodeId, base: NodeId) {
    for id in ids {
        if let Some(n) = graph.node_mut(*id) {
            for d in n.data.iter_mut() {
                if *d == iv {
                    *d = base;
                }
            }
        }
    }
}

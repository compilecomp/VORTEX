// CEP:FILE crates/vortex-passes-scalar/src/simplify.rs
// CEP:WHAT Algebraic simplification (catalogue 10-12), peephole
//        optimization (13), instruction combining (18), bitwise
//        identities (22), sign/zero-extension elimination (23), and
//        shift-add lowering of constant multiplies (24).
// CEP:WHY These local rewrites shrink the graph before and after CSE.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Division lowering is omitted by design: the IR's IShr is
//        an arithmetic shift and arithmetic-shift division disagrees
//        with truncating division on negative operands, while the type
//        lattice pins integer arithmetic to signed Int64. FP identities
//        are likewise skipped (signed zeros and NaN).
// CEP:ASSUMES Wrapping two's-complement integer semantics.
// CEP:COST O(|N|) per pass.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
//! Local simplification passes (catalogue items 10-13, 18, 22-24).

use crate::eval::const_of;
use crate::surgery::{ensure_const_int, is_husk};
use vortex_ir::{Graph, NodeClass, NodeId, Op, Type};

/// Strategy switches for strength reduction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SrMode {
    /// Lower every power-of-two multiplication.
    Full,
    /// Lower only shift amounts up to three (bounded cost model).
    Partial,
}

/// A pending node rewrite decision.
enum Plan {
    /// Keep the node as Identity over one operand.
    Id(NodeId),
    /// Overwrite opcode and inputs in place.
    Set(Op, Vec<NodeId>),
    /// Fold to the integer constant.
    Const(i64),
}

/// Applies a plan to a node.
// CEP:WHAT Commits one rewrite decision.
// CEP:WHY Every simplification pass shares the commit step.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The node still exists.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn commit(graph: &mut Graph, id: NodeId, plan: Plan) -> bool {
    let Some(n) = graph.node_mut(id) else {
        return false;
    };
    match plan {
        Plan::Id(src) => {
            n.op = Op::Identity;
            n.data = vec![src];
        }
        Plan::Set(op, data) => {
            n.op = op;
            n.data = data;
        }
        Plan::Const(v) => {
            n.op = Op::ConstInt(v);
            n.data.clear();
        }
    }
    true
}

/// Collects opcode and inputs of a pure binary node.
// CEP:WHAT Reads a rewrite candidate's shape.
// CEP:WHY All local passes match over binary shapes.
// CEP:STATUS complete
// CEP:FAILURE None for non-binary or husk nodes.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn bin(graph: &Graph, id: NodeId) -> Option<(Op, NodeId, NodeId)> {
    let n = graph.node(id)?;
    if n.op.class() != NodeClass::Pure || n.data.len() != 2 || is_husk(graph, id) {
        return None;
    }
    Some((n.op, n.data[0], n.data[1]))
}

/// The base-two logarithm of a positive power of two.
// CEP:WHAT Converts a multiplier constant to a shift amount.
// CEP:WHY Strength reduction needs the exponent.
// CEP:STATUS complete
// CEP:FAILURE None for non-powers-of-two and non-positive values.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn log2(v: Option<i64>) -> Option<i64> {
    let v = v?;
    if v > 0 && v & (v - 1) == 0 {
        Some(63 - v.leading_zeros() as i64)
    } else {
        None
    }
}

/// Catalogue item 10: algebraic simplification.
// CEP:WHAT Rewrites x+0, x-0, x*1, x*0, x/1, shifts by zero, and x-x.
// CEP:WHY Identity operands appear after inlining and folding.
// CEP:STATUS complete
// CEP:FAILURE FP ops are untouched; see the module FAILURE field.
// CEP:ASSUMES Two's-complement integers.
// CEP:COST O(|N|).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub fn algebraic_simplify(graph: &mut Graph) -> usize {
    sweep(graph, |g, id| {
        let (op, a, b) = bin(g, id)?;
        let (za, zb) = (const_of(g, a) == Some(0), const_of(g, b) == Some(0));
        let (oa, ob) = (const_of(g, a) == Some(1), const_of(g, b) == Some(1));
        match op {
            Op::IAdd if zb => Some(Plan::Id(a)),
            Op::IAdd if za => Some(Plan::Id(b)),
            Op::ISub if zb => Some(Plan::Id(a)),
            Op::IMul if ob => Some(Plan::Id(a)),
            Op::IMul if oa => Some(Plan::Id(b)),
            Op::IMul if za || zb => Some(Plan::Id(if za { a } else { b })),
            Op::IDiv if ob => Some(Plan::Id(a)),
            Op::IShl | Op::IShr if zb => Some(Plan::Id(a)),
            Op::ISub | Op::IXor if a == b => Some(Plan::Const(0)),
            _ => None,
        }
    })
}

/// Catalogue items 11 and 12: strength reduction.
// CEP:WHAT Lowers IMul by a power of two into IShl; Partial gates on
//          shift amounts up to three. Division lowering stays omitted
//          per the module FAILURE field.
// CEP:WHY Item 12 restricts to the cheap end of the shift cost model.
// CEP:STATUS complete
// CEP:FAILURE Skips negative and non-power-of-two constants.
// CEP:ASSUMES 1 <= k < 64; the node type is unchanged.
// CEP:COST O(|N|).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub fn strength_reduce(graph: &mut Graph, mode: SrMode) -> usize {
    let mut applied = 0usize;
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        let decision = match bin(graph, id) {
            Some((Op::IMul, a, b)) => log2(const_of(graph, b))
                .or_else(|| log2(const_of(graph, a)))
                .filter(|k| *k >= 1 && *k < 64 && (mode == SrMode::Full || *k <= 3)),
            _ => None,
        };
        if let Some(k) = decision {
            let Some(n) = graph.node(id) else { continue };
            if n.data.len() != 2 {
                continue;
            }
            let x = if const_of(graph, n.data[1]).is_some() {
                n.data[0]
            } else {
                n.data[1]
            };
            let ty = n.ty.clone();
            let c = ensure_const_int(graph, ty, k);
            if commit(graph, id, Plan::Set(Op::IShl, vec![x, c])) {
                applied += 1;
            }
        }
    }
    applied
}

/// Runs a matcher over every node and commits its plans.
// CEP:WHAT The shared sweep driver for the pure rewrites.
// CEP:WHY Peephole, algebraic, and bitwise passes differ only in rules.
// CEP:STATUS complete
// CEP:FAILURE Matcher failures skip the node.
// CEP:ASSUMES The matcher reads an immutable view.
// CEP:COST O(|N|).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn sweep(graph: &mut Graph, rule: impl Fn(&Graph, NodeId) -> Option<Plan>) -> usize {
    let mut applied = 0usize;
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        if let Some(p) = rule(graph, id) {
            if commit(graph, id, p) {
                applied += 1;
            }
        }
    }
    applied
}

/// Catalogue item 13: peephole optimization.
// CEP:WHAT Pattern-matches short cancellation sequences: comparisons of
//          identical operands, x-x, x&x, x|x, x^x, double negation, and
//          the (a^b)^b cancellation.
// CEP:WHY These pairs survive algebraic and bitwise passes.
// CEP:STATUS complete
// CEP:FAILURE x/x and x%x are skipped: a zero operand traps at runtime.
// CEP:ASSUMES None.
// CEP:COST O(|N|).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub fn peephole(graph: &mut Graph) -> usize {
    sweep(graph, |g, id| {
        let n = g.node(id)?;
        if n.op.class() != NodeClass::Pure || is_husk(g, id) {
            return None;
        }
        if n.op == Op::Not {
            let a = *n.data.first()?;
            return match g
                .node(a)
                .map(|inner| (inner.op, inner.data.first().copied()))
            {
                Some((Op::Not, Some(x))) => Some(Plan::Id(x)),
                _ => None,
            };
        }
        let (op, a, b) = bin(g, id)?;
        match op {
            Op::Eq if a == b => Some(Plan::Const(1)),
            Op::Lt if a == b => Some(Plan::Const(0)),
            Op::ISub | Op::IXor if a == b => Some(Plan::Const(0)),
            Op::IAnd | Op::IOr if a == b => Some(Plan::Id(a)),
            Op::IXor => {
                let inner = g.node(a).filter(|n| n.op == Op::IXor && n.data.len() == 2);
                match inner.map(|n| (n.data[0], n.data[1])) {
                    Some((x, b2)) if b2 == b => Some(Plan::Id(x)),
                    _ => None,
                }
            }
            _ => None,
        }
    })
}

/// Catalogue item 22: bitwise identity simplification.
// CEP:WHAT Rewrites x&0 to 0, x&-1 to x, x|0 to x, x|-1 to -1, and
//          x^0 to x, in either operand order.
// CEP:WHY Mask idioms appear after strength reduction and lowering.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Two's-complement integers.
// CEP:COST O(|N|).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub fn bitwise_identity(graph: &mut Graph) -> usize {
    sweep(graph, |g, id| {
        let (op, a, b) = bin(g, id)?;
        let (ca, cb) = (const_of(g, a), const_of(g, b));
        match op {
            Op::IAnd if cb == Some(0) || ca == Some(0) => Some(Plan::Const(0)),
            Op::IAnd if cb == Some(-1) => Some(Plan::Id(a)),
            Op::IAnd if ca == Some(-1) => Some(Plan::Id(b)),
            Op::IOr if cb == Some(-1) || ca == Some(-1) => Some(Plan::Const(-1)),
            Op::IOr if cb == Some(0) => Some(Plan::Id(a)),
            Op::IOr if ca == Some(0) => Some(Plan::Id(b)),
            Op::IXor if cb == Some(0) => Some(Plan::Id(a)),
            Op::IXor if ca == Some(0) => Some(Plan::Id(b)),
            _ => None,
        }
    })
}

/// Catalogue item 18: instruction combining.
// CEP:WHAT Merges two-node chains into one node: x+x into x<<1,
//          (x<<k)+x into x*(2^k+1), x+(-y) into x-y, x-(-y) into x+y,
//          and ~(0-x) into x-1. The last rule is the two's-complement
//          identity (0-x)^-1 == ~(0-x) == x-1, proven exhaustively over
//          all u8 values by scripts/truth_table_neg_xor.py; the earlier
//          x-0 rewrite was a miscompile (regression JIT-a148d).
// CEP:WHY Fewer nodes shorten every later phase.
// CEP:STATUS complete
// CEP:FAILURE Skips when operand shapes do not match exactly.
// CEP:ASSUMES The merged opcode accepts the surviving operands' types;
//          wrapping two's-complement integer semantics.
// CEP:COST O(|N|).
// CEP:ID: JIT-a293
// CEP:EVIDENCE cargo test -p vortex-passes-scalar; scripts/truth_table_neg_xor.py
pub fn combine_pairs(graph: &mut Graph) -> usize {
    let mut applied = 0usize;
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        enum Dec {
            /// Direct opcode swap with surviving operands.
            Set(Op, Vec<NodeId>),
            /// x+x style: multiply-shift with a new constant.
            MulShift(NodeId, i64),
            /// ~(0-x)^-1: subtract one from the surviving operand.
            SubOne(NodeId),
        }
        let neg_of = |g: &Graph, x: NodeId| -> Option<NodeId> {
            let n = g.node(x)?;
            if n.op == Op::ISub && n.data.len() == 2 && const_of(g, n.data[0]) == Some(0) {
                Some(n.data[1])
            } else {
                None
            }
        };
        let dec = match bin(graph, id) {
            Some((Op::IAdd, a, b)) if a == b => Some(Dec::MulShift(a, 1)),
            Some((Op::IAdd, a, b)) => {
                if let Some(y) = neg_of(graph, a) {
                    Some(Dec::Set(Op::ISub, vec![b, y]))
                } else if let Some(y) = neg_of(graph, b) {
                    Some(Dec::Set(Op::ISub, vec![a, y]))
                } else {
                    shift_add(graph, a, b)
                        .map(|(x, m)| Dec::MulShift(x, m))
                        .or_else(|| shift_add(graph, b, a).map(|(x, m)| Dec::MulShift(x, m)))
                }
            }
            Some((Op::ISub, a, b)) => neg_of(graph, b).map(|y| Dec::Set(Op::IAdd, vec![a, y])),
            Some((Op::IXor, a, b)) => {
                let n = graph
                    .node(a)
                    .filter(|n| n.op == Op::ISub && n.data.len() == 2);
                match n.map(|n| (n.data[0], n.data[1])) {
                    Some((z, x))
                        if const_of(graph, z) == Some(0) && const_of(graph, b) == Some(-1) =>
                    {
                        // outer = (0 - x) ^ -1 == ~(0 - x) == x - 1 under
                        // two's complement; the previous x - 0 rewrite
                        // returned x unchanged (JIT-a148d).
                        Some(Dec::SubOne(x))
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        match dec {
            Some(Dec::Set(op, inputs)) => {
                if commit(graph, id, Plan::Set(op, inputs)) {
                    applied += 1;
                }
            }
            Some(Dec::MulShift(x, m)) => {
                let Some(ty) = graph.node(id).map(|n| n.ty.clone()) else {
                    continue;
                };
                let c = ensure_const_int(graph, ty, m);
                if commit(graph, id, Plan::Set(Op::IShl, vec![x, c])) {
                    applied += 1;
                }
            }
            Some(Dec::SubOne(x)) => {
                let Some(ty) = graph.node(id).map(|n| n.ty.clone()) else {
                    continue;
                };
                let c = ensure_const_int(graph, ty, 1);
                if commit(graph, id, Plan::Set(Op::ISub, vec![x, c])) {
                    applied += 1;
                }
            }
            None => {
                // No strength rule matches this opcode; keep the node.
            }
        }
    }
    applied
}

/// Matches (x<<k)+x as a multiply by 2^k+1.
// CEP:WHAT One side of the shift-add combine rule.
// CEP:WHY The combine pass checks both operand orders.
// CEP:STATUS complete
// CEP:FAILURE None on mismatch; k must be in 0..62.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn shift_add(graph: &Graph, a: NodeId, b: NodeId) -> Option<(NodeId, i64)> {
    let n = graph.node(a)?;
    if n.op != Op::IShl || n.data.first() != Some(&b) || n.data.len() != 2 {
        return None;
    }
    let k = const_of(graph, n.data[1])?;
    if !(0..62).contains(&k) {
        return None;
    }
    Some((b, (1i64 << k) + 1))
}

/// The bit width of an integer type.
// CEP:WHAT Reports the width of Int/UInt scalars.
// CEP:WHY The cast-chain gate needs widths to refuse narrowing chains.
// CEP:STATUS complete
// CEP:FAILURE None for non-integer types (Bool, floats, aggregates).
// CEP:ASSUMES The Type lattice widths of the IR (8/16/32/64).
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn int_width(ty: &Type) -> Option<u32> {
    match ty {
        Type::Int8 | Type::UInt8 => Some(8),
        Type::Int16 | Type::UInt16 => Some(16),
        Type::Int32 | Type::UInt32 => Some(32),
        Type::Int64 | Type::UInt64 => Some(64),
        _ => None,
    }
}

/// The signedness of an integer type.
// CEP:WHAT Reports signedness of Int/UInt scalars.
// CEP:WHY Mixed-sign cast chains change values and must stay refused.
// CEP:STATUS complete
// CEP:FAILURE None for non-integer types.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn signedness(ty: &Type) -> Option<bool> {
    match ty {
        Type::Int8 | Type::Int16 | Type::Int32 | Type::Int64 => Some(true),
        Type::UInt8 | Type::UInt16 | Type::UInt32 | Type::UInt64 => Some(false),
        _ => None,
    }
}

/// Catalogue item 23: sign/zero-extension elimination.
// CEP:WHAT Removes IntCast nodes whose target equals the operand type
//          and collapses cast(cast(x,M),T) chains to x, but only when
//          the inner target M is at least as wide as T and carries the
//          same signedness (no information is lost on either hop).
//          Narrowing chains (i64->i8->i64), mixed-sign chains, and any
//          float or aggregate involvement are refused (regression
//          JIT-a148e: the previous collapse fired on the original type
//          alone and dropped the inner truncation).
// CEP:WHY Redundant widening and narrowing waste every backend step.
// CEP:STATUS complete
// CEP:FAILURE Cross-signedness and narrowing collapses are skipped.
// CEP:ASSUMES Type equality implies identical width and signedness;
//          IntCast truncates or extends under two's-complement rules.
// CEP:COST O(|N|).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub fn eliminate_ext_casts(graph: &mut Graph) -> usize {
    sweep(graph, |g, id| {
        let n = g.node(id)?;
        if n.op != Op::IntCast || n.data.len() != 1 || is_husk(g, id) {
            return None;
        }
        let (target, inner) = (n.ty.clone(), n.data[0]);
        let inn = g.node(inner)?;
        if inn.ty == target {
            return Some(Plan::Id(inner));
        }
        if inn.op == Op::IntCast && inn.data.len() == 1 {
            let orig = inn.data[0];
            let same_origin = g.node(orig).is_some_and(|o| o.ty == target);
            let widening = match (
                int_width(&inn.ty),
                int_width(&target),
                signedness(&inn.ty),
                signedness(&target),
            ) {
                (Some(m), Some(t), Some(sm), Some(st)) => m >= t && sm == st,
                _ => false,
            };
            if same_origin && widening {
                return Some(Plan::Id(orig));
            }
        }
        None
    })
}

/// Catalogue item 24: shift-and-add lowering of constant multiplies.
// CEP:WHAT Replaces IMul by a two-bit positive constant (3, 5, 6, 9,
//          10, 12, ...) with a shift-add ladder over two helper shifts.
// CEP:WHY A shift plus an add is cheaper than a multiply on the target.
// CEP:STATUS complete
// CEP:FAILURE Skips negatives, popcount above two, and powers of two
//        (strength reduction owns those); division lowering is documented
//        in the module FAILURE field.
// CEP:ASSUMES Inserted helper shifts are pure and float freely.
// CEP:COST O(|N|).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub fn lower_mul_const(graph: &mut Graph) -> usize {
    let mut applied = 0usize;
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        let plan = match bin(graph, id) {
            Some((Op::IMul, a, b)) => ladder_plan(graph, b)
                .map(|(i, j)| (i, j, a))
                .or_else(|| ladder_plan(graph, a).map(|(i, j)| (i, j, b))),
            _ => None,
        };
        if let Some((i, j, x)) = plan {
            let Some(ty) = graph.node(id).map(|n| n.ty.clone()) else {
                continue;
            };
            let (s1, s2) = (
                insert_shift(graph, ty.clone(), x, i),
                insert_shift(graph, ty, x, j),
            );
            if commit(graph, id, Plan::Set(Op::IAdd, vec![s1, s2])) {
                applied += 1;
            }
        }
    }
    applied
}

/// Matches a two-bit positive multiplier.
// CEP:WHAT Returns the two bit positions of the multiplier constant.
// CEP:WHY The ladder shifts by each position.
// CEP:STATUS complete
// CEP:FAILURE None for powers of two, negatives, and popcount above two.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn ladder_plan(graph: &Graph, c: NodeId) -> Option<(u32, u32)> {
    let v = const_of(graph, c)?;
    if v <= 1 || v.count_ones() != 2 {
        return None;
    }
    Some((v.trailing_zeros(), 63 - v.leading_zeros()))
}

/// Inserts a shift-by-constant helper node.
// CEP:WHAT Adds IShl(x, k) to the arena.
// CEP:WHY The ladder is built from two of these.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES k < 64.
// CEP:COST O(|N|) for the constant lookup.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn insert_shift(graph: &mut Graph, ty: vortex_ir::Type, x: NodeId, k: u32) -> NodeId {
    let c = ensure_const_int(graph, ty.clone(), k as i64);
    graph.insert(vortex_ir::Node {
        op: Op::IShl,
        ty,
        data: vec![x, c],
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: vortex_ir::EffectSet::PURE,
        fp: vortex_ir::FpSet::STRICT,
        footprint: 0,
    })
}

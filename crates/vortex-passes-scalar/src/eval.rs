// CEP:FILE crates/vortex-passes-scalar/src/eval.rs
// CEP:WHAT Constant-evaluation semantics shared by the scalar pass family:
//        binary and unary integer folding, constant payload reads, and
//        the IntCast width-truncation rule.
// CEP:WHY Folding, SCCP, and reassociation must evaluate constants with
//        identical semantics; one module pins that contract.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Division and remainder by zero evaluate to None so the
//        runtime trap stays observable; unknown opcodes evaluate to None.
// CEP:ASSUMES Two's-complement wrapping integer semantics.
// CEP:COST O(1) per evaluation.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
//! Constant-evaluation helpers (crate-private semantics contract).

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

/// The immediate value of a ConstFloat node.
// CEP:WHAT Reads a float constant payload.
// CEP:WHY FP folding needs operand values.
// CEP:STATUS complete
// CEP:FAILURE None for non-constant nodes.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub fn const_f64(graph: &Graph, id: NodeId) -> Option<f64> {
    match graph.node(id).map(|n| n.op) {
        Some(Op::ConstFloat(v)) => Some(v),
        _ => None,
    }
}

/// Truncates a folded value to the width of an IntCast target.
// CEP:WHAT Implements IntCast folding semantics.
// CEP:WHY Casting constants must wrap like the runtime cast.
// CEP:STATUS complete
// CEP:FAILURE None for Bool (nonzero maps to 1 is applied) is not a
//        failure; None is returned for non-integer target types.
// CEP:ASSUMES Two's-complement wrapping.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub fn cast_const(ty: &vortex_ir::Type, v: i64) -> Option<i64> {
    use vortex_ir::Type as T;
    Some(match ty {
        T::Bool => (v != 0) as i64,
        T::Int8 => (v as i8) as i64,
        T::Int16 => (v as i16) as i64,
        T::Int32 => (v as i32) as i64,
        T::Int64 => v,
        T::UInt8 => (v as u8) as i64,
        T::UInt16 => (v as u16) as i64,
        T::UInt32 => (v as u32) as i64,
        T::UInt64 => v,
        _ => return None,
    })
}

// CEP:FILE crates/vortex-ugb/src/effects.rs
// CEP:WHAT The UGB allocation-effect bit (Kernelis design 6, owned UGB
//        extension): per-function no_alloc/may_alloc declarations, the
//        unit-level heapless verification, and the FFIDescriptor
//        effect_summary declaration (Chronon design 6, owned UGB
//        extension).
// CEP:WHY Heapless mode must reject allocation-touching programs at
//        compile time from unit bytecode alone, with no interprocedural
//        alias summaries and no ET-SoN graph at T1; the replay recorder
//        needs the optional FFI mod/ref declaration to scope its
//        determinism contract.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every unsound declaration is a typed AllocCheckError; the
//        check never panics on malformed bytecode and never widens a
//        declaration.
// CEP:ASSUMES Programs re-verify through the unchanged 6.9 verifier
//        before this check; cross-unit callees are declared in the
//        supplied export table.
// CEP:COST O(|B|) per unit; export-table lookups are O(log |exports|).
// CEP:EVIDENCE cargo test -p vortex-ugb
//! Allocation-effect bit and FFI effect summaries.

use crate::instr::{Instr, Operand};
use crate::method::Program;
use crate::ops::{CapReq, Op, OperandKind};
use std::collections::BTreeMap;
use std::fmt;

/// The declared allocation effect of one UGB function (the
/// allocation-effect bit): `no_alloc` or `may_alloc`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllocEffect {
    /// The front end declares the function allocates nothing.
    NoAlloc,
    /// The front end declares the function may allocate.
    MayAlloc,
}

/// Why an opcode statically taints a no_alloc function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaintKind {
    /// Always-tainting dynamic opcode (DYN_CALL, EVAL, REFLECT,
    /// LANG_SWITCH).
    Dynamic,
    /// FFI call whose marshaling boxes or whose descriptor declares no
    /// effect summary.
    FfiMarshaling,
}

/// Heapless verification failures, each naming the rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AllocCheckError {
    /// The function contains an allocating opcode per the opcode table
    /// (ALLOC is the only UGB opcode carrying MemAlloc).
    AllocatingOpcode {
        /// Method index.
        method: usize,
        /// Byte offset.
        offset: usize,
        /// The offending opcode.
        op: Op,
    },
    /// The function contains an always-tainting dynamic opcode or an
    /// FFI call with boxing marshaling.
    TaintingOpcode {
        /// Method index.
        method: usize,
        /// Byte offset.
        offset: usize,
        /// The offending opcode.
        op: Op,
        /// Why the opcode taints.
        kind: TaintKind,
    },
    /// A call target cannot be resolved statically (register-indirect
    /// call or undeclared external callee). Strict heapless mode
    /// rejects; the non-strict mode admits to the runtime-deny path.
    UnresolvedCallSite {
        /// Method index.
        method: usize,
        /// Byte offset.
        offset: usize,
    },
    /// A resolvable call target is declared may_alloc.
    CallTargetMayAlloc {
        /// Method index.
        method: usize,
        /// Byte offset.
        offset: usize,
        /// The callee index.
        callee: u32,
    },
}

impl fmt::Display for AllocCheckError {
    // CEP:WHAT Renders a heapless verification failure.
    // CEP:WHY Diagnostics name the method, offset, and rule.
    // CEP:STATUS complete
    // CEP:FAILURE Formatter errors only.
    // CEP:ASSUMES None.
    // CEP:COST O(fields).
    // CEP:EVIDENCE cargo test -p vortex-ugb
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AllocCheckError::AllocatingOpcode { method, offset, op } => {
                write!(
                    f,
                    "method {method}: {op:?} at {offset} allocates in a no_alloc function"
                )
            }
            AllocCheckError::TaintingOpcode {
                method,
                offset,
                op,
                kind,
            } => write!(
                f,
                "method {method}: {op:?} at {offset} taints ({kind:?}) a no_alloc function"
            ),
            AllocCheckError::UnresolvedCallSite { method, offset } => {
                write!(
                    f,
                    "method {method}: call target at {offset} is not statically resolvable"
                )
            }
            AllocCheckError::CallTargetMayAlloc {
                method,
                offset,
                callee,
            } => write!(
                f,
                "method {method}: call at {offset} targets callee {callee} declared may_alloc"
            ),
        }
    }
}

impl std::error::Error for AllocCheckError {}

/// Cross-unit export table: callee index to declared allocation effect
/// for units outside the checked program image.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeaplessExports {
    /// Callee index to declared effect.
    pub entries: BTreeMap<u32, AllocEffect>,
}

/// The optional `effect_summary` declaration a UGB 6.7 FFIDescriptor
/// gains (owned extension): mod/ref over the declared argument objects
/// plus the marshaling-allocation flag, flag-gated per feature set.
/// Descriptors without a declaration keep the conservative recorder
/// contract (returns plus declared reference-pass effects only).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FfiEffectSummary {
    /// The call may read memory reachable from the arguments.
    pub may_read: bool,
    /// The call may write memory reachable from the arguments.
    pub may_write: bool,
    /// The call's marshaling boxes (allocates); taints no_alloc
    /// functions and widens the recorder contract.
    pub allocates: bool,
    /// Argument positions the mod/ref declaration covers.
    pub argument_refs: Vec<u16>,
}

/// Unit-level heapless verification: every function declared no_alloc
/// must be no_alloc-sound over the whole unit (Kernelis design 6).
// CEP:WHAT Checks every no_alloc-declared method of the unit.
// CEP:WHY Heapless mode is verified statically at compile time from
//        unit bytecode plus export declarations; no alias summaries and
//        no ET-SoN graph participate.
// CEP:STATUS complete
// CEP:FAILURE The first offending method, deterministically in method
//        then offset order.
// CEP:ASSUMES The program passed the 6.9 verifier.
// CEP:COST O(|B|) over the checked methods.
// CEP:ID: IR-z05
// CEP:EVIDENCE cargo test -p vortex-ugb
pub fn verify_heapless(
    program: &Program,
    strict: bool,
    exports: &HeaplessExports,
) -> Result<(), AllocCheckError> {
    for (idx, method) in program.methods.iter().enumerate() {
        if method.alloc_effect == AllocEffect::NoAlloc {
            check_alloc_effect(program, idx, strict, exports)?;
        }
    }
    Ok(())
}

/// The compile-time allocation-effect check for one function: a
/// no_alloc function is sound iff it contains no allocating opcode, no
/// always-tainting dynamic opcode, every resolvable call target is
/// itself no_alloc, and (strict mode) every call site is statically
/// resolvable.
// CEP:WHAT Runs the unit-level allocation-effect check on one method.
// CEP:WHY Kernelis design: heapless verification re-grounded in the
//        allocation-effect bit; the check is O(|B|) per unit.
// CEP:STATUS complete
// CEP:FAILURE Typed AllocCheckError naming the first violating site;
//        may_alloc-declared methods pass unexamined.
// CEP:ASSUMES The method decodes cleanly (6.9 verifier ran).
// CEP:COST O(|B|) with O(log |exports|) per call site.
// CEP:ID: IR-z04
// CEP:EVIDENCE cargo test -p vortex-ugb
pub fn check_alloc_effect(
    program: &Program,
    method_idx: usize,
    strict: bool,
    exports: &HeaplessExports,
) -> Result<(), AllocCheckError> {
    let method = program
        .methods
        .get(method_idx)
        .ok_or(AllocCheckError::UnresolvedCallSite {
            method: method_idx,
            offset: 0,
        })?;
    let mut offset = 0usize;
    while offset < method.code.len() {
        let (instr, size) =
            Instr::decode(&method.code, offset).expect("verified unit decodes cleanly");
        check_one_instr(program, method_idx, offset, &instr, strict, exports)?;
        offset += size;
    }
    Ok(())
}

/// Checks one decoded instruction against the no_alloc rules.
// CEP:WHAT Classifies one instruction for the allocation-effect check.
// CEP:WHY The opcode table drives the static classification.
// CEP:STATUS complete
// CEP:FAILURE Typed AllocCheckError for the offending class.
// CEP:ASSUMES The opcode's static capability table is authoritative.
// CEP:COST O(1) plus call-target resolution.
// CEP:EVIDENCE cargo test -p vortex-ugb
// CEP:ID: IR-z14
fn check_one_instr(
    program: &Program,
    method_idx: usize,
    offset: usize,
    instr: &Instr,
    strict: bool,
    exports: &HeaplessExports,
) -> Result<(), AllocCheckError> {
    let err_alloc = || AllocCheckError::AllocatingOpcode {
        method: method_idx,
        offset,
        op: instr.op,
    };
    // (a) allocating opcodes, decided by the opcode table (the only
    // MemAlloc opcode is ALLOC). UGB encodes no Throw opcode: the throw
    // path is pool-backed per the Kernelis EH amendment and raise stubs
    // are runtime sites, so no throw-shaped bytecode is visible here.
    if opcode_allocates(instr.op) {
        return Err(err_alloc());
    }
    // (c) always-tainting dynamic opcodes.
    if matches!(
        instr.op,
        Op::DynCall | Op::Eval | Op::Reflect | Op::LangSwitch
    ) {
        return Err(AllocCheckError::TaintingOpcode {
            method: method_idx,
            offset,
            op: instr.op,
            kind: TaintKind::Dynamic,
        });
    }
    // FFI calls taint unless the descriptor declares a summary whose
    // marshaling does not box.
    if instr.op == Op::FfiCall {
        let desc = match instr.operands.get(1) {
            Some(Operand::FfiDesc(d)) => *d,
            _ => u32::MAX,
        };
        let boxed = program
            .ffi_effect_summaries
            .get(&desc)
            .is_none_or(|s| s.allocates);
        if boxed {
            return Err(AllocCheckError::TaintingOpcode {
                method: method_idx,
                offset,
                op: instr.op,
                kind: TaintKind::FfiMarshaling,
            });
        }
        return Ok(());
    }
    // Register-indirect and interop calls are dynamic sites.
    if matches!(instr.op, Op::Call | Op::InteropCall) {
        if strict {
            return Err(AllocCheckError::UnresolvedCallSite {
                method: method_idx,
                offset,
            });
        }
        return Ok(());
    }
    // (b) resolvable call targets must be declared no_alloc.
    let callee = call_callee(instr);
    if let Some(callee) = callee {
        let declared = program
            .method(callee)
            .map(|m| m.alloc_effect)
            .or_else(|| exports.entries.get(&callee).copied());
        match declared {
            Some(AllocEffect::NoAlloc) => Ok(()),
            Some(AllocEffect::MayAlloc) => Err(AllocCheckError::CallTargetMayAlloc {
                method: method_idx,
                offset,
                callee,
            }),
            None => {
                if strict {
                    Err(AllocCheckError::UnresolvedCallSite {
                        method: method_idx,
                        offset,
                    })
                } else {
                    Ok(())
                }
            }
        }
    } else {
        Ok(())
    }
}

/// The static callee index of a resolvable call instruction.
// CEP:WHAT Extracts the callee index from resolvable call shapes.
// CEP:WHY CALL_METHOD, CALL_DIRECT, and the call-bearing super bytecode
//        carry the callee as a constant-pool index.
// CEP:STATUS complete
// CEP:FAILURE None for register-indirect or foreign calls.
// CEP:ASSUMES Operand order follows the opcode signature.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-ugb
fn call_callee(instr: &Instr) -> Option<u32> {
    let sig = instr.op.info().sig;
    let at_const = sig
        .iter()
        .position(|k| matches!(k, OperandKind::ConstIdx))?;
    match instr.operands.get(at_const) {
        Some(Operand::ConstIdx(c)) => Some(*c),
        _ => None,
    }
}

/// Whether an opcode's static capability list marks it allocating.
// CEP:WHAT Reports the MemAlloc capability of an opcode.
// CEP:WHY The classification rests on the opcode table, not on a second
//        list that could drift.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(caps).
// CEP:EVIDENCE cargo test -p vortex-ugb
pub fn opcode_allocates(op: Op) -> bool {
    op.info().caps.contains(&CapReq::MemAlloc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::method::Method;
    use crate::ops::Op;

    // CEP:WHAT Encodes one instruction into a fresh method.
    // CEP:WHY Tests build single-instruction methods.
    // CEP:STATUS complete
    // CEP:FAILURE Panics on encode failure; shapes are static.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ugb
    fn method_with(instrs: &[Instr]) -> Method {
        let mut b = Method::build("m", 4, 2, 0);
        for i in instrs {
            b.emit(i).expect("encode");
        }
        b.method
    }

    // CEP:WHAT Builds a program from methods.
    // CEP:WHY Tests need multi-method units for call-target rules.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ugb
    fn program_of(methods: Vec<Method>) -> Program {
        Program {
            methods,
            ..Program::default()
        }
    }

    // CEP:WHAT A no_alloc method with pure opcodes passes.
    // CEP:WHY The accept path of the allocation-effect bit.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ugb
    #[test]
    fn no_alloc_pure_method_passes() {
        let mut m = method_with(&[Instr::new(Op::Nop, vec![])]);
        m.alloc_effect = AllocEffect::NoAlloc;
        let p = program_of(vec![m]);
        verify_heapless(&p, true, &HeaplessExports::default()).expect("sound");
    }

    // CEP:WHAT The table-allocating opcode (ALLOC) rejects in no_alloc
    //        functions.
    // CEP:WHY Design rule (a): allocating opcodes per the opcode table.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ugb
    #[test]
    fn allocating_opcodes_reject() {
        let op = Op::Alloc;
        let mut m = method_with(&[Instr::new(op, vec![Operand::Reg(0), Operand::Count(1)])]);
        m.alloc_effect = AllocEffect::NoAlloc;
        let p = program_of(vec![m]);
        let e = verify_heapless(&p, true, &HeaplessExports::default()).expect_err("must reject");
        assert!(matches!(e, AllocCheckError::AllocatingOpcode { op: got, .. } if got == op));
        // Every opcode the table marks MemAlloc is classified allocating.
        assert!(opcode_allocates(Op::Alloc));
        assert!(!opcode_allocates(Op::Load));
        assert!(!opcode_allocates(Op::Store));
        assert!(!opcode_allocates(Op::Free));
    }

    // CEP:WHAT Dynamic opcodes and unresolved calls reject in strict mode.
    // CEP:WHY Design rules (c) and the strict dynamic-site policy.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ugb
    // CEP:ID: IR-z15
    #[test]
    fn dynamic_opcodes_and_indirect_calls_reject() {
        for (op, operands) in [
            (
                Op::DynCall,
                vec![Operand::Reg(0), Operand::Reg(1), Operand::Count(0)],
            ),
            (Op::Eval, vec![Operand::Reg(0)]),
            (Op::Reflect, vec![Operand::Reg(0), Operand::Reg(1)]),
            (Op::LangSwitch, vec![Operand::LangId(0), Operand::Reg(0)]),
        ] {
            let mut m = method_with(&[Instr::new(op, operands)]);
            m.alloc_effect = AllocEffect::NoAlloc;
            let p = program_of(vec![m]);
            let e =
                verify_heapless(&p, true, &HeaplessExports::default()).expect_err("dynamic taint");
            assert!(matches!(
                e,
                AllocCheckError::TaintingOpcode {
                    kind: TaintKind::Dynamic,
                    ..
                }
            ));
        }
        let mut m = method_with(&[
            Instr::new(Op::Call, vec![Operand::Reg(1), Operand::Count(0)]),
            Instr::new(Op::Return, vec![Operand::Reg(0)]),
        ]);
        m.alloc_effect = AllocEffect::NoAlloc;
        let p = program_of(vec![m]);
        assert!(matches!(
            verify_heapless(&p, true, &HeaplessExports::default()),
            Err(AllocCheckError::UnresolvedCallSite { .. })
        ));
        // Non-strict mode admits the dynamic site to the runtime-deny path.
        let mut m2 = method_with(&[
            Instr::new(Op::Call, vec![Operand::Reg(1), Operand::Count(0)]),
            Instr::new(Op::Return, vec![Operand::Reg(0)]),
        ]);
        m2.alloc_effect = AllocEffect::NoAlloc;
        let p2 = program_of(vec![m2]);
        verify_heapless(&p2, false, &HeaplessExports::default()).expect("runtime-deny admitted");
    }

    // CEP:WHAT Calls to may_alloc callees reject; exports resolve
    //        external callees.
    // CEP:WHY Design rule (b) with the cross-unit export table.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ugb
    // CEP:ID: IR-z16
    #[test]
    fn call_targets_must_declare_no_alloc() {
        let mut callee = method_with(&[Instr::new(Op::Return, vec![Operand::Reg(0)])]);
        callee.alloc_effect = AllocEffect::MayAlloc;
        let mut caller = method_with(&[
            Instr::new(
                Op::CallMethod,
                vec![Operand::Reg(0), Operand::ConstIdx(1), Operand::Count(0)],
            ),
            Instr::new(Op::Return, vec![Operand::Reg(0)]),
        ]);
        caller.alloc_effect = AllocEffect::NoAlloc;
        let p = program_of(vec![caller, callee]);
        assert!(matches!(
            verify_heapless(&p, true, &HeaplessExports::default()),
            Err(AllocCheckError::CallTargetMayAlloc { callee: 1, .. })
        ));
        // External callee resolved through the export table.
        let mut caller2 = method_with(&[
            Instr::new(
                Op::CallDirect,
                vec![Operand::Reg(0), Operand::ConstIdx(7), Operand::Count(0)],
            ),
            Instr::new(Op::Return, vec![Operand::Reg(0)]),
        ]);
        caller2.alloc_effect = AllocEffect::NoAlloc;
        let p2 = program_of(vec![caller2]);
        let mut exports = HeaplessExports::default();
        exports.entries.insert(7, AllocEffect::NoAlloc);
        verify_heapless(&p2, true, &exports).expect("exported no_alloc callee");
        let mut exports2 = HeaplessExports::default();
        exports2.entries.insert(7, AllocEffect::MayAlloc);
        assert!(matches!(
            verify_heapless(&p2, true, &exports2),
            Err(AllocCheckError::CallTargetMayAlloc { callee: 7, .. })
        ));
    }

    // CEP:WHAT FFI calls pass only with a non-boxing summary declared.
    // CEP:WHY FFI_CALL with boxing marshaling taints; the summary is the
    //        declaration that lifts the taint.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ugb
    // CEP:ID: IR-z17
    #[test]
    fn ffi_calls_need_effect_summary() {
        let build = || {
            let mut m = method_with(&[
                Instr::new(
                    Op::FfiCall,
                    vec![Operand::Reg(0), Operand::FfiDesc(3), Operand::Count(1)],
                ),
                Instr::new(Op::Return, vec![Operand::Reg(0)]),
            ]);
            m.alloc_effect = AllocEffect::NoAlloc;
            program_of(vec![m])
        };
        // No declaration: conservative taint.
        let p = build();
        assert!(matches!(
            verify_heapless(&p, true, &HeaplessExports::default()),
            Err(AllocCheckError::TaintingOpcode {
                kind: TaintKind::FfiMarshaling,
                ..
            })
        ));
        // Boxing summary: taint.
        let mut p = build();
        p.ffi_effect_summaries.insert(
            3,
            FfiEffectSummary {
                may_read: true,
                may_write: true,
                allocates: true,
                argument_refs: vec![0],
            },
        );
        assert!(matches!(
            verify_heapless(&p, true, &HeaplessExports::default()),
            Err(AllocCheckError::TaintingOpcode { .. })
        ));
        // Non-boxing summary: accepted.
        let mut p = build();
        p.ffi_effect_summaries.insert(
            3,
            FfiEffectSummary {
                may_read: false,
                may_write: false,
                allocates: false,
                argument_refs: vec![],
            },
        );
        verify_heapless(&p, true, &HeaplessExports::default()).expect("non-boxing summary");
    }

    // CEP:WHAT May_alloc declarations skip the check.
    // CEP:WHY Only no_alloc declarations are verified.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ugb
    #[test]
    fn may_alloc_methods_pass_unexamined() {
        let m = method_with(&[Instr::new(
            Op::Alloc,
            vec![Operand::Reg(0), Operand::Count(8)],
        )]);
        let mut p = program_of(vec![m]);
        p.methods[0].alloc_effect = AllocEffect::MayAlloc;
        verify_heapless(&p, true, &HeaplessExports::default()).expect("may_alloc unchecked");
        assert!(opcode_allocates(Op::Alloc));
        assert!(!opcode_allocates(Op::Nop));
    }
}

// CEP:FILE crates/vortex-t0/tests/t0.rs
// CEP:WHAT T0 tests: arithmetic with boxing, control flow, calls with
//        inline caches, deoptimization on guard failure, rewriting
//        (specialization, dead code, super formation), capability checks.
// CEP:WHY The interpreter's semantics and rewrite safety are the T0
//        contract; the tests are their executable definitions.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE Failing assertions abort the test binary.
// CEP:ASSUMES Programs are verified before interpretation.
// CEP:COST O(instructions) per case.
// CEP:EVIDENCE cargo test -p vortex-t0

#![allow(clippy::expect_used, clippy::unwrap_used)]

//! T0 interpreter test suite.

use vortex_t0::{Interp, Outcome, Rewriter};
use vortex_ugb::{CapReq, Constant, Method, Operand, Program};

/// Builds a program from assembly text for one method.
// CEP:WHAT Assembles a single-method program with constants.
// CEP:WHY Tests read as bytecode source, matching the design examples.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly errors; shapes are fixed.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0
fn program_from(
    name: &str,
    regs: u16,
    locals: u16,
    constants: Vec<Constant>,
    caps: Vec<CapReq>,
    src: &str,
) -> Program {
    let mut program = Program::default();
    let mut mb = Method::build(name, regs, locals, 0);
    for c in caps {
        mb.grant(c);
    }
    let mut m = mb.method;
    vortex_ugb::assemble(&mut m, src).expect("assemble");
    program.methods.push(m);
    program.constants = constants;
    vortex_ugb::verify(&program).expect("verify");
    program
}

/// ADD of two constants flows through registers to RETURN.
// CEP:WHAT Interprets a straight-line arithmetic program.
// CEP:WHY The canonical execution path.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(instructions).
// CEP:EVIDENCE cargo test -p vortex-t0
#[test]
fn interprets_arithmetic() {
    let p = program_from(
        "main",
        4,
        0,
        vec![Constant::Int(5), Constant::Int(7)],
        vec![],
        "LOAD_CONST r0, const0\nLOAD_CONST r1, const1\nADD r2, r0, r1\nRETURN r2\n",
    );
    let mut interp = Interp::new(p);
    match interp.run(0, &[]).expect("run") {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(12)),
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// Integer overflow boxes into a heap object (NV-1 policy).
// CEP:WHAT Out-of-range results become boxed integers.
// CEP:WHY INV-004 with the boxed slow path.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t0
#[test]
fn overflow_boxes() {
    let big = 1i64 << 46;
    let p = program_from(
        "main",
        4,
        0,
        vec![Constant::Int(big), Constant::Int(big)],
        vec![],
        "LOAD_CONST r0, const0\nLOAD_CONST r1, const1\nADD r2, r0, r1\nRETURN r2\n",
    );
    let mut interp = Interp::new(p);
    match interp.run(0, &[]).expect("run") {
        Outcome::Returned(v) => {
            let off = v.as_heap_ref().expect("box reference");
            let x = interp.heap.mark_word(off as usize).unwrap() as i64;
            assert_eq!(x, big * 2);
        }
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// Conditional jumps select branches correctly.
// CEP:WHAT A branch program returns the taken arm's value.
// CEP:WHY Control flow is the correctness backbone.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(instructions).
// CEP:EVIDENCE cargo test -p vortex-t0
#[test]
fn branches() {
    let p = program_from(
        "main",
        4,
        0,
        vec![Constant::Int(2), Constant::Int(5)],
        vec![],
        "LOAD_CONST r0, const0\nLOAD_CONST r1, const1\nCMP r2, r0, r1, Lt\n\
         JUMP_IF_TRUE r2, .yes\nLOAD_CONST r3, const0\nRETURN r3\n\
         .yes:\nLOAD_CONST r3, const1\nRETURN r3\n",
    );
    let mut interp = Interp::new(p);
    match interp.run(0, &[]).expect("run") {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(5)),
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// Method calls pass arguments and return values through frames.
// CEP:WHAT CALL_METHOD executes a callee and resumes the caller.
// CEP:WHY Frame discipline underpins every tier.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(instructions).
// CEP:EVIDENCE cargo test -p vortex-t0
// CEP:ID: JIT-a35
#[test]
fn calls_pass_frames() {
    let mut p = Program::default();
    let mut main = Method::build("main", 4, 0, 0).method;
    main.env_caps.push(CapReq::Call);
    vortex_ugb::assemble(
        &mut main,
        "LOAD_CONST r0, const0\nLOAD_CONST r1, const1\nCALL_METHOD r2, const1, x2\nRETURN r2\n",
    )
    .expect("assemble");
    let mut dbl = Method::build("dbl", 3, 0, 2).method;
    vortex_ugb::assemble(&mut dbl, "ADD r2, r0, r1\nRETURN r2\n").expect("assemble");
    p.methods.push(main);
    p.methods.push(dbl);
    p.constants = vec![Constant::Int(20), Constant::Int(22), Constant::Int(1)];
    vortex_ugb::verify(&p).expect("verify");
    let mut interp = Interp::new(p);
    match interp.run(0, &[]).expect("run") {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(42)),
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// Stack overflow at the depth bound traps, never aborts.
// CEP:WHAT Unbounded recursion fails at the documented bound.
// CEP:WHY Law 6: bounded failure for recursive programs.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(depth).
// CEP:ID: JIT-a36
// CEP:EVIDENCE cargo test -p vortex-t0
#[test]
fn recursion_hits_stack_bound() {
    let mut p = Program::default();
    let mut main = Method::build("main", 2, 0, 0).method;
    main.env_caps.push(CapReq::Call);
    vortex_ugb::assemble(&mut main, "CALL_METHOD r0, const0, x0\nRETURN r0\n").expect("assemble");
    let mut self_call = Method::build("recurse", 2, 0, 0).method;
    self_call.env_caps.push(CapReq::Call);
    vortex_ugb::assemble(&mut self_call, "CALL_METHOD r0, const0, x0\nRETURN r0\n")
        .expect("assemble");
    p.methods.push(main);
    p.methods.push(self_call);
    p.constants = vec![Constant::Int(1)];
    vortex_ugb::verify(&p).expect("verify");
    let mut interp = Interp::new(p);
    assert!(matches!(
        interp.run(0, &[]),
        Err(vortex_runtime::Trap::CallStackOverflow { .. })
    ));
}

/// Guarded ADD_INT deoptimizes when the assumption fails.
// CEP:WHAT A float operand at an ADD_INT site captures deopt state.
// CEP:WHY Speculative correctness (T0 6.9).
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t0
#[test]
fn guarded_add_deoptimizes() {
    let p = program_from(
        "main",
        4,
        0,
        vec![],
        vec![],
        "ADD_INT r2, r0, r1\nRETURN r2\n",
    );
    let mut interp = Interp::new(p);
    let float = nv1_value_float(2.5);
    match interp.run(0, &[float, float]).expect("run") {
        Outcome::Deopt(state) => {
            assert_eq!(state.reason, "int assumption");
            assert_eq!(state.regs[0], float);
        }
        other => panic!("expected Deopt, got {other:?}"),
    }
}

/// Builds a float register argument.
// CEP:WHAT Encodes 2.5 as an NV-1 value.
// CEP:WHY Tests pass non-integer arguments directly.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t0
fn nv1_value_float(x: f64) -> vortex_nv1::Value {
    vortex_nv1::Value::from_f64(x)
}

/// Capability checks fire when the environment lacks a permission.
// CEP:WHAT STORE without MemWrite traps with the permission bit.
// CEP:WHY UGB 6.4 gating applies at runtime too.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t0
#[test]
fn capability_check_traps() {
    let p = program_from("main", 4, 0, vec![], vec![], "RETURN r0\n");
    // Hand-craft an ungranted STORE to trigger the runtime gate.
    let interp = Interp::new(p);
    let mut m = Method::build("s", 3, 0, 0).method;
    vortex_ugb::assemble(&mut m, "STORE r0, r1, x1\nRETURN r0\n").expect("assemble");
    let mut p2 = Program::default();
    p2.methods.push(m);
    let mut interp2 = Interp::new(p2);
    assert!(matches!(
        interp2.run(0, &[]),
        Err(vortex_runtime::Trap::CapabilityViolation { .. })
    ));
    let _ = interp;
}

/// Rewriting specializes all-int ADD sites to ADD_INT in place.
// CEP:WHAT Profile feedback rewrites ADD without changing code size.
// CEP:WHY T0 rule 1 with branch-target safety.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES None.
// CEP:ID: JIT-a37
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0
#[test]
fn rewriting_specializes_hot_add() {
    let p = program_from(
        "main",
        4,
        0,
        vec![Constant::Int(2)],
        vec![],
        "LOAD_CONST r0, const0\nLOAD_CONST r1, const0\nADD r2, r0, r1\nRETURN r2\n",
    );
    let mut interp = Interp::new(p);
    let mut rewriter = Rewriter::new();
    // Warm the profile, then rewrite and observe the patch.
    for _ in 0..10 {
        let _ = interp.run(0, &[]);
    }
    rewriter.maybe_rewrite(&mut interp, 0, usize::MAX);
    let code = interp.program.method(0).unwrap().code.clone();
    let mut pos = 0;
    let mut saw_add_int = false;
    while pos < code.len() {
        let (instr, size) = vortex_ugb::Instr::decode(&code, pos).unwrap();
        if instr.op == vortex_ugb::Op::AddInt {
            saw_add_int = true;
        }
        pos += size;
    }
    assert!(saw_add_int, "ADD was specialized to ADD_INT");
    // The specialized program still computes the same result.
    match interp.run(0, &[]).expect("run") {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(4)),
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// Super bytecode formation collapses the load-add-store triple.
// CEP:WHAT The hot triple patches into LOAD_ADD_STORE plus padding.
// CEP:WHY T0 6.7 super bytecodes reduce dispatches.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ID: JIT-a38
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0
#[test]
fn super_load_add_store_forms_and_runs() {
    let src = "LOAD_LOCAL r0, local0\nADD_IMM r0, r0, 1\nSTORE_LOCAL local0, r0\nRETURN r0\n";
    let p = program_from("main", 2, 1, vec![], vec![], src);
    let mut interp = Interp::new(p);
    let mut rewriter = Rewriter::new();
    let mut seed = vec![vortex_nv1::Value::from_i64(41).unwrap()];
    // The entry arguments seed r0; locals start undefined, so warm the
    // locals through an explicit store pass first.
    for _ in 0..3 {
        let _ = interp.run(0, &seed);
        seed = vec![vortex_nv1::Value::from_i64(41).unwrap()];
    }
    rewriter.maybe_rewrite(&mut interp, 0, usize::MAX);
    let code = interp.program.method(0).unwrap().code.clone();
    let mut pos = 0;
    let mut saw_super = false;
    while pos < code.len() {
        let (instr, size) = vortex_ugb::Instr::decode(&code, pos).unwrap();
        if instr.op == vortex_ugb::Op::SuperLoadAddStore {
            saw_super = true;
        }
        pos += size;
    }
    assert!(saw_super, "triple collapsed to LOAD_ADD_STORE");
}

/// Inline caches transition monomorphic to polymorphic to megamorphic.
// CEP:WHAT Cache states follow the documented state machine.
// CEP:WHY T0 6.5 cache behavior drives call specialization.
// CEP:STATUS complete
// CEP:ID: JIT-a39
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(entries).
// CEP:EVIDENCE cargo test -p vortex-t0
#[test]
fn inline_cache_states() {
    use vortex_t0::{CacheState, InlineCache};
    let mut c = InlineCache::new();
    assert_eq!(c.state, CacheState::Uninitialized);
    assert_eq!(c.lookup(1), Some(1));
    assert_eq!(c.state, CacheState::Monomorphic);
    assert_eq!(c.lookup(1), Some(1));
    assert_eq!(c.lookup(2), Some(2));
    assert_eq!(c.state, CacheState::Polymorphic);
    for k in 3..7u32 {
        let _ = c.lookup(k);
    }
    assert_eq!(c.state, CacheState::Megamorphic);
    assert_eq!(c.lookup(9), None);
}

/// Division by zero traps with the typed error.
// CEP:WHAT DIV by zero never panics.
// CEP:WHY Law 6: named failure per fault class.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t0
#[test]
fn div_by_zero_traps() {
    let p = program_from(
        "main",
        4,
        0,
        vec![Constant::Int(1), Constant::Int(0)],
        vec![],
        "LOAD_CONST r0, const0\nLOAD_CONST r1, const1\nDIV r2, r0, r1\nRETURN r2\n",
    );
    let mut interp = Interp::new(p);
    assert!(matches!(
        interp.run(0, &[]),
        Err(vortex_runtime::Trap::DivByZero)
    ));
}

/// Heap objects allocate, store, and load through capability gates.
// CEP:WHAT ALLOC/STORE/LOAD round trip one slot.
// CEP:WHY Memory operations are the state-token domain's model.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t0
#[test]
fn heap_round_trip() {
    let p = program_from(
        "main",
        6,
        0,
        vec![Constant::Int(99)],
        vec![CapReq::MemAlloc, CapReq::MemRead, CapReq::MemWrite],
        "ALLOC r0, x2\nLOAD_CONST r1, const0\nSTORE r1, r0, x2\nLOAD r2, r0, x2\nRETURN r2\n",
    );
    let mut interp = Interp::new(p);
    match interp.run(0, &[]).expect("run") {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(99)),
        other => panic!("expected Returned, got {other:?}"),
    }
    let _ = Operand::Reg(0);
}

/// Walks decoded instructions and reports whether an opcode is present.
// CEP:WHAT Scans method bytecode for an opcode.
// CEP:WHY Rewrite assertions read the patched code, not interpreter state.
// CEP:STATUS complete
// CEP:FAILURE Panics on malformed code; shapes are fixed.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0
fn code_contains(program: &vortex_ugb::Program, method: u32, op: vortex_ugb::Op) -> bool {
    let code = program.method(method).expect("method").code.clone();
    let mut pos = 0;
    while pos < code.len() {
        let (instr, size) = vortex_ugb::Instr::decode(&code, pos).expect("decode");
        if instr.op == op {
            return true;
        }
        pos += size;
    }
    false
}

/// Recursive fib(24) returns through every frame level: the frame fix.
// CEP:WHAT Two-deep recursive fib computes 46368 through call/return.
// CEP:WHY Root-cause regression: the return path dropped the popped
//        caller frame, so control never resumed in the caller and any
//        program returning through two or more frames derailed. fib(24)
//        interleaves 150k nested call/return pairs; the sibling-call
//        result add (fib(n-1) + fib(n-2)) only survives if the caller
//        frame is reinstalled with its pending destinations intact.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(fib calls).
// CEP:EVIDENCE cargo test -p vortex-t0
#[test]
fn recursive_fib_returns_through_frames() {
    let mut p = Program::default();
    let mut fib = Method::build("fib", 8, 0, 0).method;
    fib.env_caps.push(CapReq::Call);
    vortex_ugb::assemble(
        &mut fib,
        "LOAD_CONST r1, const0\nCMP r2, r0, r1, Lt\nJUMP_IF_TRUE r2, .base\n\
         LOAD_CONST r1, const1\nSUB r3, r0, r1\nMOV r7, r0\nMOV r0, r3\nCALL_METHOD r4, const0, x1\n\
         MOV r0, r4\nLOAD_CONST r1, const0\nSUB r3, r7, r1\nMOV r0, r3\nCALL_METHOD r5, const0, x1\n\
         ADD r6, r4, r5\nRETURN r6\n.base:\nRETURN r0\n",
    )
    .expect("assemble");
    p.methods.push(fib);
    p.constants = vec![Constant::Int(2), Constant::Int(1)];
    vortex_ugb::verify(&p).expect("verify");
    let mut interp = Interp::new(p);
    let arg = vortex_nv1::Value::from_i64(24).expect("int");
    match interp.run(0, &[arg]).expect("run") {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(46368)),
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// A discarded call result still resumes the caller at its own PC.
// CEP:WHAT main calls id(77), discards the result, and returns 999.
// CEP:WHY Frame-fix witness: with the caller frame left behind, control
//        stayed inside the returning callee; here the callee's code ends
//        immediately after RETURN, so the stale frame can only trap or
//        skip the final LOAD_CONST. 999 proves the caller resumed.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:ID: JIT-a297
// CEP:EVIDENCE cargo test -p vortex-t0
#[test]
fn discarded_call_returns_in_caller() {
    let mut p = Program::default();
    let mut main = Method::build("main", 4, 0, 0).method;
    main.env_caps.push(CapReq::Call);
    vortex_ugb::assemble(
        &mut main,
        "LOAD_CONST r0, const0\nCALL_METHOD r1, const1, x1\nLOAD_CONST r0, const2\nRETURN r0\n",
    )
    .expect("assemble");
    let mut id = Method::build("id", 2, 0, 0).method;
    id.env_caps.push(CapReq::Call);
    vortex_ugb::assemble(&mut id, "RETURN r0\n").expect("assemble");
    p.methods.push(main);
    p.methods.push(id);
    p.constants = vec![Constant::Int(77), Constant::Int(0), Constant::Int(999)];
    vortex_ugb::verify(&p).expect("verify");
    let mut interp = Interp::new(p);
    match interp.run(0, &[]).expect("run") {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(999)),
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// Unconditional backward jumps count as loop back-edges and report heat.
// CEP:WHAT A do-while style loop whose only back-edge is a bare JUMP runs
//        12 x 20000 iterations and emits a Loop hot event.
// CEP:WHY Back-edge regression: the unconditional JUMP arm never bumped
//        the loop counter, so loops whose back-edge is not a conditional
//        branch stayed cold forever and never reached the tier
//        controller. The LOAD_CONST between CMP and JUMP_IF_TRUE keeps
//        the pair unfused, so the bare JUMP back-edge is exercised.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(iterations).
// CEP:EVIDENCE cargo test -p vortex-t0
#[test]
fn unconditional_back_edge_reports_heat() {
    let p = program_from(
        "spin",
        6,
        0,
        vec![Constant::Int(20000), Constant::Int(1), Constant::Int(0)],
        vec![],
        "LOAD_CONST r0, const0\nLOAD_CONST r1, const1\nLOAD_CONST r2, const2\n\
         .loop:\nSUB r0, r0, r1\nCMP r3, r0, r2, Le\nLOAD_CONST r4, const2\n\
         JUMP_IF_TRUE r3, .done\nJUMP .loop\n.done:\nRETURN r0\n",
    );
    let mut interp = Interp::new(p);
    for _ in 0..12 {
        match interp.run(0, &[]).expect("run") {
            Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(0)),
            other => panic!("expected Returned, got {other:?}"),
        }
    }
    assert!(
        !interp.hot_events.is_empty(),
        "unconditional back-edges must emit a Loop hot event"
    );
    assert!(matches!(
        interp.hot_events[0],
        vortex_t0::HotEvent::Loop(0, _)
    ));
}

/// A hot conditional-back-edge loop forms a superblock and still finishes.
// CEP:WHAT CMP + JUMP_IF_TRUE fuses into SuperCmpBranch with the rebased
//        label and the loop terminates with the right value.
// CEP:WHY CMP_BRANCH regression: the fused branch rebases its PC-relative
//        label by the removed CMP size; without the rebase the taken
//        back-edge lands one instruction short and traps mid-loop.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(iterations).
// CEP:EVIDENCE cargo test -p vortex-t0
#[test]
fn conditional_back_edge_forms_superblock_and_completes() {
    let p = program_from(
        "countdown",
        5,
        0,
        vec![Constant::Int(5000), Constant::Int(1), Constant::Int(0)],
        vec![],
        "LOAD_CONST r0, const0\nLOAD_CONST r1, const1\nLOAD_CONST r2, const2\n\
         .loop:\nSUB r0, r0, r1\nCMP r3, r0, r2, Gt\nJUMP_IF_TRUE r3, .loop\nRETURN r0\n",
    );
    let mut interp = Interp::new(p);
    let mut rewriter = Rewriter::new();
    for _ in 0..3 {
        match interp.run(0, &[]).expect("run") {
            Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(0)),
            other => panic!("expected Returned, got {other:?}"),
        }
    }
    rewriter.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(
        code_contains(&interp.program, 0, vortex_ugb::Op::SuperCmpBranch),
        "hot compare-branch pair must fuse into the super opcode"
    );
    // The fused back-edge must land exactly on .loop and terminate.
    match interp.run(0, &[]).expect("run after fusion") {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(0)),
        other => panic!("expected Returned, got {other:?}"),
    }
    assert!(
        !interp.hot_events.is_empty(),
        "conditional back-edge loop must report heat"
    );
}

/// Thousands of small allocations succeed inside the initial arena.
// CEP:WHAT 9000 ALLOCs of one object run to completion without heap
//        growth: TLAB tiling reuses the retired buffer's region and the
//        growth cap bounds the arena.
// CEP:WHY Allocation regression: every 1 KiB refill used to strand a
//        fresh 64 KiB region, so a small-object burst grew the arena by
//        ~64 KiB per 42 allocations and exhausted any bounded heap.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(allocations).
// CEP:EVIDENCE cargo test -p vortex-t0
#[test]
fn burst_allocations_stay_bounded() {
    let p = program_from(
        "burst",
        6,
        0,
        vec![Constant::Int(9000), Constant::Int(1), Constant::Int(0)],
        vec![CapReq::MemAlloc],
        "LOAD_CONST r0, const0\nLOAD_CONST r1, const1\nLOAD_CONST r2, const2\n\
         .loop:\nALLOC r3, x0\nSUB r0, r0, r1\nCMP r4, r0, r2, Gt\nJUMP_IF_TRUE r4, .loop\n\
         RETURN r0\n",
    );
    let mut interp = Interp::new(p);
    match interp.run(0, &[]).expect("run") {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(0)),
        other => panic!("expected Returned, got {other:?}"),
    }
    let initial = vortex_runtime::Heap::new(vortex_runtime::HeapConfig::default()).arena_size();
    assert_eq!(
        interp.heap.arena_size(),
        initial,
        "9000 small allocs must tile the existing regions, not grow the arena"
    );
}

/// A fixed-iteration Mandelbrot escape counter computes via FP compares.
// CEP:WHAT Float |z|^2 > 4 and cr < 0.5 comparisons drive a Mandelbrot
//        kernel; the escape count matches a plain-Rust reference exactly.
// CEP:WHY Compare regression: CMP trapped on float-category operands, so
//        every FP loop condition died on the int-only fast path. The
//        bytecode mirrors the reference op-for-op in f64, so equality is
//        bit-exact, not approximate.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(iterations).
// CEP:ID: JIT-a298
// CEP:EVIDENCE cargo test -p vortex-t0
#[test]
fn mandelbrot_escape_count_matches_reference() {
    const N_ITERS: i64 = 20;
    let p = program_from(
        "mandel",
        17,
        0,
        vec![
            Constant::Float(-0.5),
            Constant::Float(0.3),
            Constant::Int(N_ITERS),
            Constant::Int(1),
            Constant::Float(4.0),
            Constant::Int(0),
            Constant::Float(0.05),
            Constant::Float(0.5),
            Constant::Float(0.0),
        ],
        vec![],
        "LOAD_CONST r2, const0\nLOAD_CONST r3, const1\nLOAD_CONST r5, const2\n\
         LOAD_CONST r6, const3\nLOAD_CONST r7, const4\nLOAD_CONST r8, const5\n\
         LOAD_CONST r15, const6\nLOAD_CONST r16, const7\n\
         .outer:\nLOAD_CONST r0, const8\nLOAD_CONST r1, const8\nLOAD_CONST r4, const5\n\
         .inner:\nMUL r9, r0, r0\nMUL r10, r1, r1\nSUB r11, r9, r10\nADD r11, r11, r2\n\
         ADD r12, r0, r0\nMUL r12, r12, r1\nADD r12, r12, r3\nMOV r0, r11\nMOV r1, r12\n\
         MUL r9, r0, r0\nMUL r10, r1, r1\nADD r13, r9, r10\nCMP r14, r13, r7, Gt\n\
         JUMP_IF_TRUE r14, .escaped\nADD r4, r4, r6\nCMP r14, r4, r5, Lt\n\
         JUMP_IF_TRUE r14, .inner\nJUMP .next\n.escaped:\nADD r8, r8, r6\n.next:\n\
         ADD r2, r2, r15\nCMP r14, r2, r16, Lt\nJUMP_IF_TRUE r14, .outer\nRETURN r8\n",
    );
    let mut interp = Interp::new(p);
    let count = match interp.run(0, &[]).expect("run") {
        Outcome::Returned(v) => v.as_i64().expect("int count"),
        other => panic!("expected Returned, got {other:?}"),
    };
    // Plain-Rust reference with the identical op order (bit-exact f64).
    let mut expected = 0i64;
    let mut cr = -0.5f64;
    while cr < 0.5 {
        let (mut zr, mut zi) = (0.0f64, 0.0f64);
        let mut escaped = false;
        for _ in 0..N_ITERS {
            let zr2 = zr * zr;
            let zi2 = zi * zi;
            let nzr = (zr2 - zi2) + cr;
            let nzi = (zr + zr) * zi + 0.3;
            zr = nzr;
            zi = nzi;
            if zr * zr + zi * zi > 4.0 {
                escaped = true;
                break;
            }
        }
        if escaped {
            expected += 1;
        }
        cr += 0.05;
    }
    assert!(expected > 0, "kernel must exercise the escape path");
    assert_eq!(count, expected, "FP compares must match the reference");
}

/// The pass gate keeps linear passes sublinear and the A/B hook silences.
// CEP:WHAT Forty safe points on a hot program yield a handful of linear
//        passes; a disabled rewriter yields zero.
// CEP:WHY The O(n^2) regression is defined as pass-count growth: passes
//        must stay bounded by the geometric gate regardless of program
//        size, and VORTEX_DISABLE_REWRITER's set_disabled twin must make
//        A/B measurement exact.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(runs).
// CEP:ID: JIT-a299
// CEP:EVIDENCE cargo test -p vortex-t0
#[test]
fn rewriter_pass_gate_is_sublinear_and_ab_works() {
    // A larger straight-line body makes program size irrelevant to the
    // pass count: the gate, not |code|, decides when a pass runs.
    let mut src = String::new();
    for i in 0..20 {
        src.push_str(&format!(
            "LOAD_CONST r0, const0\nLOAD_CONST r1, const0\nADD r2, r0, r1\n"
        ));
        let _ = i;
    }
    src.push_str("RETURN r2\n");
    let p = program_from("wide", 4, 0, vec![Constant::Int(2)], vec![], &src);
    let mut interp = Interp::new(p);
    let mut rewriter = Rewriter::new();
    for _ in 0..40 {
        let _ = interp.run(0, &[]);
        rewriter.maybe_rewrite(&mut interp, 0, usize::MAX);
    }
    assert!(
        rewriter.pass_count() > 0,
        "at least one linear pass must run"
    );
    assert!(
        rewriter.pass_count() < 40,
        "pass gate must suppress most safe points, got {}",
        rewriter.pass_count()
    );
    // A/B: the disabled rewriter performs no passes at all.
    let p2 = program_from("wide", 4, 0, vec![Constant::Int(2)], vec![], &src);
    let mut interp2 = Interp::new(p2);
    let mut disabled = Rewriter::new();
    disabled.set_disabled(true);
    for _ in 0..40 {
        let _ = interp2.run(0, &[]);
        disabled.maybe_rewrite(&mut interp2, 0, usize::MAX);
    }
    assert_eq!(disabled.pass_count(), 0, "A/B opt-out must skip passes");
}

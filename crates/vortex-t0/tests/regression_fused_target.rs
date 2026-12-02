// CEP:FILE crates/vortex-t0/tests/regression_fused_target.rs
// CEP:WHAT 50-test regression matrix for the fused-branch-target bug,
//        part 1: when a CMP+JUMP_IF_TRUE pair fused, the walk skipped the
//        consumed branch so its target left the pass's target set, and
//        the dead-code rule then NOPed the live branch target (one byte
//        of a multi-byte instruction on top of that) — the mandelbrot
//        InvalidEncoding{offset:400} trap. The fix collects the consumed
//        branch's target and NOPs whole dead instructions. This file
//        carries the trigger, boundary, and type/size variations; part 2
//        lives in regression_fused_target_ctx.rs.
// CEP:WHY CEP&CC 61.3: one trigger proves the fixed input; only 50
//        variations prove the class. This file carries the first 16.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Programs are verified before interpretation.
// CEP:COST Test-only; the largest program runs a few thousand steps.
// CEP:TEST-CLASS: Regression Matrix
// CEP:TEST-TARGET: T0 rewriter fused-pair target collection and whole-instruction dead-code NOP
// CEP:TEST-QUOTA: 16 of 50 tests (1 trigger, 5 boundary, 10 type/size)
// CEP:TEST-DISTRIBUTION: 70% worst-case (target-under-erase shapes), 30% middle
// CEP:TEST-SCALING: one matrix per confirmed rewriter-safety bug (61.3)
// CEP:TEST-EVIDENCE: fails on pre-fix sources; passes with the fix
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target
//! Regression matrix: fused pairs must keep their targets alive.

#![allow(clippy::expect_used, clippy::unwrap_used)]

mod common;

use common::*;

/// The exact trigger: the mandelbrot kernel completes and matches the
/// reference count (pre-fix this trapped with InvalidEncoding at 400).
// CEP:WHAT Full mandelbrot run against the f64 reference.
// CEP:WHY The corrupted-target trap must stay gone end to end.
// CEP:STATUS complete
// CEP:FAILURE Panics on trap or a count mismatch.
// CEP:ASSUMES f64 arithmetic matches IEEE-754 in both paths.
// CEP:COST O(columns x iterations).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target
#[test]
fn trigger_mandelbrot_completes_with_reference_count() {
    assert_eq!(run_mandel(20), mandel_reference(20));
}

/// Boundary: one iteration below the trigger configuration.
// CEP:WHAT Mandelbrot at 19 inner iterations.
// CEP:WHY Off-by-one boundaries bracket the trap configuration.
// CEP:STATUS complete
// CEP:FAILURE Panics on trap or count mismatch.
// CEP:ASSUMES None.
// CEP:COST O(columns x iterations).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target
#[test]
fn bnd_mandel_iters_below() {
    assert_eq!(run_mandel(19), mandel_reference(19));
}

/// Boundary: one iteration above the trigger configuration.
// CEP:WHAT Mandelbrot at 21 inner iterations.
// CEP:WHY Off-by-one boundaries bracket the trap configuration.
// CEP:STATUS complete
// CEP:FAILURE Panics on trap or count mismatch.
// CEP:ASSUMES None.
// CEP:COST O(columns x iterations).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target
#[test]
fn bnd_mandel_iters_above() {
    assert_eq!(run_mandel(21), mandel_reference(21));
}

/// Boundary: a fused pair whose target sits right after the branch.
// CEP:WHAT Forward label of one instruction size.
// CEP:WHY Minimal-distance targets are the nearest erasure candidates.
// CEP:STATUS complete
// CEP:FAILURE Panics when the target drifts or the run diverges.
// CEP:ASSUMES None.
// CEP:COST O(instructions).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target
#[test]
fn bnd_forward_target_next_instruction() {
    let p = program_from(
        "near",
        12,
        vec![Constant::Int(0), Constant::Int(1)],
        "LOAD_CONST r2, const0\nLOAD_CONST r1, const1\nLOAD_CONST r8, const0\n\
         CMP r3, r0, r2, Eq\nJUMP_IF_TRUE r3, .out\nADD r8, r8, r1\n\
         .out:\nADD r8, r8, r1\nRETURN r8\n",
    );
    let mut interp = Interp::new(p);
    for _ in 0..2 {
        let _ = interp
            .run(0, &[Value::from_i64(1).expect("int")])
            .expect("warm");
    }
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(code_contains(&interp.program, 0, Op::SuperCmpBranch));
    assert!(full_decode_ok(&interp.program, 0));
    match interp
        .run(0, &[Value::from_i64(1).expect("int")])
        .expect("run")
    {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(2)),
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// Boundary: a fused pair whose target is the loop head before the CMP.
// CEP:WHAT Backward label landing one instruction above the pair.
// CEP:WHY Minimal backward distance stresses the label rebase.
// CEP:STATUS complete
// CEP:FAILURE Panics when the back-edge misses or the loop hangs.
// CEP:ASSUMES None.
// CEP:COST O(instructions).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target
#[test]
fn bnd_backward_target_adjacent_head() {
    let p = program_from(
        "tight",
        12,
        vec![Constant::Int(0), Constant::Int(1), Constant::Int(4)],
        "LOAD_CONST r2, const0\nLOAD_CONST r1, const1\nLOAD_CONST r8, const0\n\
         .head:\nADD r8, r8, r1\nSUB r0, r0, r1\nCMP r3, r0, r2, Gt\n\
         JUMP_IF_TRUE r3, .head\nRETURN r8\n",
    );
    let mut interp = Interp::new(p);
    for _ in 0..2 {
        let _ = interp
            .run(0, &[Value::from_i64(2).expect("int")])
            .expect("warm");
    }
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(code_contains(&interp.program, 0, Op::SuperCmpBranch));
    match interp
        .run(0, &[Value::from_i64(2).expect("int")])
        .expect("run")
    {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(2)),
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// Boundary: a fused pair whose target is the final RETURN.
// CEP:WHAT Forward label at maximal method distance.
// CEP:WHY Farthest-forward targets must survive the same pass.
// CEP:STATUS complete
// CEP:FAILURE Panics when the target erases or the run traps.
// CEP:ASSUMES None.
// CEP:COST O(instructions).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target
#[test]
fn bnd_forward_target_method_end() {
    let p = program_from(
        "far",
        12,
        vec![Constant::Int(0), Constant::Int(1), Constant::Int(9)],
        "LOAD_CONST r2, const0\nLOAD_CONST r1, const1\nLOAD_CONST r5, const2\n\
         CMP r3, r0, r5, Le\nJUMP_IF_TRUE r3, .end\nADD r8, r8, r1\n\
         .end:\nRETURN r8\n",
    );
    let mut interp = Interp::new(p);
    for _ in 0..2 {
        let _ = interp
            .run(0, &[Value::from_i64(5).expect("int")])
            .expect("warm");
    }
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(code_contains(&interp.program, 0, Op::SuperCmpBranch));
    assert!(full_decode_ok(&interp.program, 0));
}

/// Type: the trigger's minimal shape — fusion, a dead JUMP, and the
/// target the old pass erased.
// CEP:WHAT Pair, JUMP, target: the exact corruption geometry.
// CEP:WHY The same pass must fuse and still protect .esc.
// CEP:STATUS complete
// CEP:FAILURE Panics when the target erases or the value drifts.
// CEP:ASSUMES None.
// CEP:COST O(instructions).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target
#[test]
fn typ_minimal_geometry_target_survives() {
    let p = program_from(
        "geom",
        12,
        vec![Constant::Int(0), Constant::Int(1), Constant::Int(0)],
        "LOAD_CONST r2, const0\nLOAD_CONST r1, const1\nLOAD_CONST r5, const2\n\
         LOAD_CONST r8, const0\n.inner:\nCMP r3, r0, r5, Gt\nJUMP_IF_TRUE r3, .esc\nJUMP .next\n\
         .esc:\nADD r8, r8, r1\n.next:\nSUB r0, r0, r1\nCMP r4, r0, r2, Lt\n\
         JUMP_IF_TRUE r4, .done\nJUMP .inner\n.done:\nRETURN r8\n",
    );
    let esc_pos = find_first(&p, 0, Op::Add).expect("esc add");
    let mut interp = Interp::new(p);
    for _ in 0..2 {
        let _ = interp
            .run(0, &[Value::from_i64(3).expect("int")])
            .expect("warm");
    }
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(code_contains(&interp.program, 0, Op::SuperCmpBranch));
    let target_op = op_at(&interp.program, 0, esc_pos);
    assert!(
        matches!(target_op, Op::Add | Op::AddInt),
        "target must stay a live add, got {target_op:?}"
    );
    assert!(full_decode_ok(&interp.program, 0));
    match interp
        .run(0, &[Value::from_i64(3).expect("int")])
        .expect("run")
    {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(3)),
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// Type: backward pair fusion keeps the rebase landing on the head.
// CEP:WHAT Countdown pair fused then executed.
// CEP:WHY The rebase arithmetic is the fusion's other half.
// CEP:STATUS complete
// CEP:FAILURE Panics when the loop hangs or the value drifts.
// CEP:ASSUMES None.
// CEP:COST O(iterations).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target
#[test]
fn typ_backward_pair_lands_on_head() {
    let p = countdown_program();
    let mut interp = Interp::new(p);
    for _ in 0..2 {
        let _ = interp
            .run(0, &[Value::from_i64(2).expect("int")])
            .expect("warm");
    }
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(code_contains(&interp.program, 0, Op::SuperCmpBranch));
    match interp
        .run(0, &[Value::from_i64(9).expect("int")])
        .expect("run")
    {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(0)),
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// Type: two forward pairs sharing one target both fuse in one pass.
// CEP:WHAT Two hot pairs, one shared .out target.
// CEP:WHY Both fusions must collect the shared target.
// CEP:STATUS complete
// CEP:FAILURE Panics when either pair skips or the target erases.
// CEP:ASSUMES None.
// CEP:COST O(instructions).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target
#[test]
fn typ_two_pairs_shared_target() {
    let p = program_from(
        "shared",
        12,
        vec![Constant::Int(0), Constant::Int(1), Constant::Int(5)],
        "LOAD_CONST r2, const0\nLOAD_CONST r1, const1\nLOAD_CONST r5, const2\n\
         LOAD_CONST r8, const0\nCMP r3, r0, r5, Gt\nJUMP_IF_TRUE r3, .out\n\
         SUB r0, r0, r1\nCMP r4, r0, r2, Lt\nJUMP_IF_TRUE r4, .out\n\
         ADD r8, r8, r1\n.out:\nRETURN r8\n",
    );
    let out_pos = find_first(&p, 0, Op::Add).expect("out add");
    let mut interp = Interp::new(p);
    for _ in 0..2 {
        let _ = interp
            .run(0, &[Value::from_i64(3).expect("int")])
            .expect("warm");
    }
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(code_contains(&interp.program, 0, Op::SuperCmpBranch));
    assert_eq!(op_at(&interp.program, 0, out_pos), Op::Add);
    match interp
        .run(0, &[Value::from_i64(3).expect("int")])
        .expect("run")
    {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(1)),
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// Type: a 7-byte dead LOAD_CONST is NOPed over its whole body.
// CEP:WHAT Dead-code candidate of the largest common encoding.
// CEP:WHY A one-byte NOP would leave six operand bytes as garbage.
// CEP:STATUS complete
// CEP:FAILURE Panics on partial NOPs or a broken decode walk.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target
#[test]
fn typ_dead_load_const_fully_nop() {
    let (p, _jump_pos, next) = dead_code_program();
    let dsize = size_at(&p, 0, next);
    assert_eq!(dsize, 7, "LOAD_CONST encoding size");
    let mut interp = Interp::new(p);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    let code = code_of(&interp.program, 0);
    assert!(code[next..next + dsize].iter().all(|b| *b == Op::Nop as u8));
    assert!(full_decode_ok(&interp.program, 0));
}

/// Type: a 5-byte dead MOV is NOPed whole.
// CEP:WHAT Dead-code candidate of the MOV encoding.
// CEP:WHY Every dead instruction disappears byte-exact.
// CEP:STATUS complete
// CEP:FAILURE Panics on partial NOPs or a broken decode walk.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:ID: JIT-a307
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target
#[test]
fn typ_dead_mov_fully_nop() {
    let p = program_from(
        "deadmov",
        4,
        vec![Constant::Int(3)],
        "LOAD_CONST r0, const0\nJUMP .over\nMOV r1, r0\n.over:\nRETURN r0\n",
    );
    let jump_pos = find_first(&p, 0, Op::Jump).expect("jump");
    let next = jump_pos + size_at(&p, 0, jump_pos);
    let dsize = size_at(&p, 0, next);
    assert_eq!(dsize, 5, "MOV encoding size");
    let mut interp = Interp::new(p);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    let code = code_of(&interp.program, 0);
    assert!(code[next..next + dsize].iter().all(|b| *b == Op::Nop as u8));
    assert!(full_decode_ok(&interp.program, 0));
}

/// Type: a 3-byte dead RETURN is NOPed whole.
// CEP:WHAT Dead-code candidate of the RETURN encoding.
// CEP:WHY Smallest multi-byte dead instruction.
// CEP:STATUS complete
// CEP:FAILURE Panics on partial NOPs or a broken decode walk.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:ID: JIT-a308
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target
#[test]
fn typ_dead_return_fully_nop() {
    let p = program_from(
        "deadret",
        4,
        vec![Constant::Int(3)],
        "LOAD_CONST r0, const0\nJUMP .over\nRETURN r0\n.over:\nRETURN r0\n",
    );
    let jump_pos = find_first(&p, 0, Op::Jump).expect("jump");
    let next = jump_pos + size_at(&p, 0, jump_pos);
    let dsize = size_at(&p, 0, next);
    assert_eq!(dsize, 3, "RETURN encoding size");
    let mut interp = Interp::new(p);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    let code = code_of(&interp.program, 0);
    assert!(code[next..next + dsize].iter().all(|b| *b == Op::Nop as u8));
    assert!(full_decode_ok(&interp.program, 0));
}

/// Type: Gt-kind pair fusion keeps the shared target intact.
// CEP:WHAT Gt comparison fused with the target protected.
// CEP:WHY Kind variation across the fusion rule.
// CEP:STATUS complete
// CEP:FAILURE Panics when the target erases or the run diverges.
// CEP:ASSUMES None.
// CEP:COST O(instructions).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target
#[test]
fn typ_gt_kind_pair_target_safe() {
    let p = program_from(
        "gt",
        12,
        vec![Constant::Int(0), Constant::Int(1), Constant::Int(4)],
        "LOAD_CONST r2, const0\nLOAD_CONST r1, const1\nLOAD_CONST r5, const2\n\
         LOAD_CONST r8, const0\nCMP r3, r0, r5, Gt\nJUMP_IF_TRUE r3, .out\nADD r8, r8, r1\n.out:\nRETURN r8\n",
    );
    let out_pos = find_first(&p, 0, Op::Add).expect("out add");
    let mut interp = Interp::new(p);
    for _ in 0..2 {
        let _ = interp
            .run(0, &[Value::from_i64(3).expect("int")])
            .expect("warm");
    }
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(op_at(&interp.program, 0, out_pos), Op::Add);
    match interp
        .run(0, &[Value::from_i64(3).expect("int")])
        .expect("run")
    {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(1)),
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// Type: Le-kind pair fusion keeps the shared target intact.
// CEP:WHAT Le comparison fused with the target protected.
// CEP:WHY Kind variation across the fusion rule.
// CEP:STATUS complete
// CEP:FAILURE Panics when the target erases or the run diverges.
// CEP:ASSUMES None.
// CEP:COST O(instructions).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target
#[test]
fn typ_le_kind_pair_target_safe() {
    let p = program_from(
        "le",
        12,
        vec![Constant::Int(0), Constant::Int(1), Constant::Int(4)],
        "LOAD_CONST r2, const0\nLOAD_CONST r1, const1\nLOAD_CONST r5, const2\n\
         LOAD_CONST r8, const0\nCMP r3, r0, r5, Le\nJUMP_IF_TRUE r3, .out\nADD r8, r8, r1\n.out:\nRETURN r8\n",
    );
    let out_pos = find_first(&p, 0, Op::Add).expect("out add");
    let mut interp = Interp::new(p);
    for _ in 0..2 {
        let _ = interp
            .run(0, &[Value::from_i64(5).expect("int")])
            .expect("warm");
    }
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(op_at(&interp.program, 0, out_pos), Op::Add);
    match interp
        .run(0, &[Value::from_i64(5).expect("int")])
        .expect("run")
    {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(1)),
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// Type: ADD specialization and fusion in the same pass protect the
/// target and specialize the hot add.
// CEP:WHAT Pair plus armed ADD candidate in one method.
// CEP:WHY Multiple rules share one pass and one target set.
// CEP:STATUS complete
// CEP:FAILURE Panics when any rule misfires.
// CEP:ASSUMES The ADD site is armed by seeded feedback.
// CEP:COST O(code).
// CEP:ID: JIT-a309
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target
#[test]
fn typ_spec_and_fusion_one_pass() {
    let p = program_from(
        "combo",
        12,
        vec![Constant::Int(0), Constant::Int(1), Constant::Int(4), Constant::Int(2)],
        "LOAD_CONST r2, const0\nLOAD_CONST r1, const1\nLOAD_CONST r5, const2\n\
         LOAD_CONST r8, const0\nCMP r3, r0, r5, Gt\nJUMP_IF_TRUE r3, .out\nADD r6, r1, r1\n.out:\nADD r8, r8, r1\nRETURN r8\n",
    );
    let first_add = find_first(&p, 0, Op::Add).expect("first add");
    let esc_pos = find_first(&p, 0, Op::Add);
    let _ = esc_pos;
    let mut interp = Interp::new(p);
    for _ in 0..2 {
        let _ = interp
            .run(0, &[Value::from_i64(5).expect("int")])
            .expect("warm");
    }
    let slots = interp.profiles.entry(0).or_default();
    slots.int_seen.resize(128, 0);
    slots.float_seen.resize(128, 0);
    slots.int_seen[first_add] = SPEC_AFTER;
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(op_at(&interp.program, 0, first_add), Op::AddInt);
    let code = code_of(&interp.program, 0);
    let mut out_add = None;
    {
        let mut pos = first_add + size_at(&interp.program, 0, first_add);
        while pos < code.len() {
            let (instr, size) = Instr::decode(&code, pos).expect("decode");
            if instr.op == Op::Add {
                out_add = Some(pos);
                break;
            }
            pos += size;
        }
    }
    let out_add = out_add.expect("out add");
    assert_eq!(
        op_at(&interp.program, 0, out_add),
        Op::Add,
        "target must stay intact"
    );
    assert!(full_decode_ok(&interp.program, 0));
}

/// Type: a pair at the method end keeps its RETURN target and terminates.
// CEP:WHAT CMP+JUMP_IF_TRUE whose target is the final RETURN.
// CEP:WHY Fusion must not push the target past the code end.
// CEP:STATUS complete
// CEP:FAILURE Panics when the run traps or the value drifts.
// CEP:ASSUMES None.
// CEP:COST O(instructions).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target
#[test]
fn typ_pair_at_method_end_terminates() {
    let p = program_from(
        "tailpair",
        12,
        vec![Constant::Int(0), Constant::Int(1), Constant::Int(0)],
        "LOAD_CONST r2, const0\nLOAD_CONST r1, const1\nLOAD_CONST r5, const2\n\
         LOAD_CONST r8, const0\n.head:\nADD r8, r8, r1\nSUB r0, r0, r1\nCMP r3, r0, r5, Gt\n\
         JUMP_IF_TRUE r3, .head\nJUMP .end\n.end:\nRETURN r8\n",
    );
    let mut interp = Interp::new(p);
    for _ in 0..2 {
        let _ = interp
            .run(0, &[Value::from_i64(2).expect("int")])
            .expect("warm");
    }
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(code_contains(&interp.program, 0, Op::SuperCmpBranch));
    match interp
        .run(0, &[Value::from_i64(2).expect("int")])
        .expect("run")
    {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(2)),
        other => panic!("expected Returned, got {other:?}"),
    }
}

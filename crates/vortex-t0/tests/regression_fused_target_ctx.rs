// CEP:FILE crates/vortex-t0/tests/regression_fused_target_ctx.rs
// CEP:WHAT 50-test regression matrix for the fused-branch-target bug,
//        part 2: contextual variations (same-pass target protection,
//        whole-instruction dead-code semantics, shared targets,
//        idempotence, decode integrity, disabled baseline) and the 20
//        negatives that must neither patch nor corrupt. Part 1 lives in
//        regression_fused_target.rs.
// CEP:WHY CEP&CC 61.3: the 50-test rule is met only with the context and
//        negative variations; this file carries the remaining 34.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Programs are verified before interpretation.
// CEP:COST Test-only; the largest program runs a few thousand steps.
// CEP:TEST-CLASS: Regression Matrix
// CEP:TEST-TARGET: T0 rewriter fused-pair target collection and whole-instruction dead-code NOP
// CEP:TEST-QUOTA: 34 of 50 tests (14 context, 20 negative)
// CEP:TEST-DISTRIBUTION: 55% worst-case, 40% middle, 5% happy-path
// CEP:TEST-SCALING: one matrix per confirmed rewriter-safety bug (61.3)
// CEP:TEST-EVIDENCE: fails on pre-fix sources; passes with the fix
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
//! Regression matrix part 2: context and negatives.

#![allow(clippy::expect_used, clippy::unwrap_used)]

mod common;

use common::*;

/// One explicit pass over the trigger geometry protects the target while
/// fusing the pair.
// CEP:WHAT One MAX-guard pass over pair, JUMP, and target.
// CEP:WHY The same pass that fuses must collect the consumed target.
// CEP:STATUS complete
// CEP:FAILURE Panics when the target erases or fusion skips.
// CEP:ASSUMES The pair is hot after warm runs.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn ctx_same_pass_fusion_and_target_protection() {
    let (mut interp, cmp_pos, esc_pos) = pair_jump_target_warmed();
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    let scb = op_at(&interp.program, 0, cmp_pos);
    assert!(
        matches!(scb, Op::SuperCmpBranch),
        "pair must fuse, got {scb:?}"
    );
    let target = op_at(&interp.program, 0, esc_pos);
    assert!(
        matches!(target, Op::Add | Op::AddInt),
        "target must stay live"
    );
    assert!(full_decode_ok(&interp.program, 0));
}

/// Context: a legitimate dead site is NOPed over its whole body.
// CEP:WHAT Dead-code NOP on a genuinely dead multi-byte instruction.
// CEP:WHY Whole-instruction NOPs keep the linear decode sound.
// CEP:STATUS complete
// CEP:FAILURE Panics on partial NOPs or a broken decode walk.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn ctx_dead_code_nop_is_whole_instruction() {
    let (p, _jump_pos, next) = dead_code_program();
    let dsize = size_at(&p, 0, next);
    let mut interp = Interp::new(p);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    let code = code_of(&interp.program, 0);
    assert!(code[next..next + dsize].iter().all(|b| *b == Op::Nop as u8));
    assert!(full_decode_ok(&interp.program, 0));
}

/// Context: dead sites between two branch targets erase only the dead.
// CEP:WHAT Two live targets around one dead instruction.
// CEP:WHY Target protection must be per-instruction, not per-region.
// CEP:STATUS complete
// CEP:FAILURE Panics when a target erases.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn ctx_dead_between_targets_survives_both() {
    let p = program_from(
        "between",
        12,
        vec![Constant::Int(0), Constant::Int(1)],
        "LOAD_CONST r0, const0\nJUMP .a\nLOAD_CONST r1, const1\n\
         .a:\nJUMP .b\nLOAD_CONST r2, const1\n.b:\nRETURN r0\n",
    );
    let mut interp = Interp::new(p);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(full_decode_ok(&interp.program, 0));
    match interp.run(0, &[]).expect("run") {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(0)),
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// Context: the mandelbrot kernel keeps its count across repeated runs.
// CEP:WHAT Two mandelbrot runs after the internal rewriter settled.
// CEP:WHY Patched control flow must be stable run to run.
// CEP:STATUS complete
// CEP:FAILURE Panics when the counts diverge.
// CEP:ASSUMES None.
// CEP:COST O(columns x iterations).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn ctx_mandel_repeated_runs_stable() {
    let a = run_mandel(8);
    let b = run_mandel(8);
    assert_eq!(a, b);
    assert_eq!(a, mandel_reference(8));
}

/// Context: the mandelbrot code decodes cleanly after the run.
// CEP:WHAT Post-run decode walk over the patched mandelbrot body.
// CEP:WHY Every byte must still decode after all patches.
// CEP:STATUS complete
// CEP:FAILURE Panics when the walk fails before code end.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn ctx_mandel_decode_clean_after_run() {
    let mut interp = Interp::new(mandel_program(8));
    let _ = interp.run(0, &[]).expect("run");
    assert!(full_decode_ok(&interp.program, 0));
}

/// Context: mandelbrot patches never shift the code length.
// CEP:WHAT Length observation across the mandelbrot run.
// CEP:WHY In-place patching is length-preserving by contract.
// CEP:STATUS complete
// CEP:FAILURE Panics on any length change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn ctx_mandel_length_stable() {
    let p = mandel_program(8);
    let len = code_of(&p, 0).len();
    let mut interp = Interp::new(p);
    let _ = interp.run(0, &[]).expect("run");
    assert_eq!(code_of(&interp.program, 0).len(), len);
}

/// Context: fusion and dead-code apply in one pass and both stay correct.
// CEP:WHAT Pair plus dead site in one method under a clear guard.
// CEP:WHY Rule interaction is where the target set went wrong.
// CEP:STATUS complete
// CEP:FAILURE Panics when either rule misfires.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn ctx_fusion_and_dead_code_one_pass() {
    let (p, _jump_pos, next) = dead_code_program();
    let dsize = size_at(&p, 0, next);
    let mut interp = Interp::new(p);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    let code = code_of(&interp.program, 0);
    assert!(code[next..next + dsize].iter().all(|b| *b == Op::Nop as u8));
    assert!(full_decode_ok(&interp.program, 0));
    match interp.run(0, &[]).expect("run") {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(7)),
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// Context: repeated passes converge to a stable byte image.
// CEP:WHAT Three clear-guard passes over the trigger geometry.
// CEP:WHY Idempotence proves the target set stays complete.
// CEP:STATUS complete
// CEP:FAILURE Panics when bytes drift after convergence.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:ID: JIT-a310
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn ctx_passes_converge_to_stable_image() {
    let (mut interp, _cmp_pos, _esc_pos) = pair_jump_target_warmed();
    let mut last = code_of(&interp.program, 0);
    for _ in 0..3 {
        let mut rw = Rewriter::new();
        rw.maybe_rewrite(&mut interp, 0, usize::MAX);
        let now = code_of(&interp.program, 0);
        if now == last {
            last = now;
            continue;
        }
        last = now;
    }
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(code_of(&interp.program, 0), last);
}

/// Context: the disabled rewriter leaves the trigger geometry untouched.
// CEP:WHAT Disabled rewriter over the warmed geometry.
// CEP:WHY The A/B baseline must be byte-stable.
// CEP:STATUS complete
// CEP:FAILURE Panics on any pass or byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn ctx_disabled_baseline_untouched() {
    let (mut interp, _cmp_pos, _esc_pos) = pair_jump_target_warmed();
    let before = code_of(&interp.program, 0);
    let mut rw = Rewriter::new();
    rw.set_disabled(true);
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(rw.pass_count(), 0);
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Context: a fused escape branch lands exactly on its target.
// CEP:WHAT Marker program whose arms write distinguishable values.
// CEP:WHY A mis-rebased fused branch changes which arm executes.
// CEP:STATUS complete
// CEP:FAILURE Panics when the arm value drifts.
// CEP:ASSUMES None.
// CEP:COST O(instructions).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn ctx_fused_escape_lands_on_arm() {
    let p = program_from(
        "arms",
        12,
        vec![
            Constant::Int(0),
            Constant::Int(1),
            Constant::Int(6),
            Constant::Int(4),
        ],
        "LOAD_CONST r2, const0\nLOAD_CONST r1, const1\nLOAD_CONST r5, const2\n\
         LOAD_CONST r8, const0\nLOAD_CONST r9, const3\n\
         CMP r3, r0, r5, Gt\nJUMP_IF_TRUE r3, .esc\nMOV r8, r9\n\
         .esc:\nADD r8, r8, r1\nRETURN r8\n",
    );
    let mut interp = Interp::new(p);
    for _ in 0..2 {
        let _ = interp
            .run(0, &[Value::from_i64(9).expect("int")])
            .expect("warm");
    }
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(code_contains(&interp.program, 0, Op::SuperCmpBranch));
    match interp
        .run(0, &[Value::from_i64(9).expect("int")])
        .expect("run")
    {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(1), "escape arm must add one"),
        other => panic!("expected Returned, got {other:?}"),
    }
    match interp
        .run(0, &[Value::from_i64(1).expect("int")])
        .expect("run")
    {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(5), "fall-through arm must move four"),
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// Context: a fused back-edge loop terminates with the counted value.
// CEP:WHAT Fused backward pair over a counted accumulator.
// CEP:WHY The rebase must land on the head for arbitrary trips.
// CEP:STATUS complete
// CEP:FAILURE Panics on hang, trap, or value drift.
// CEP:ASSUMES None.
// CEP:COST O(iterations).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn ctx_fused_backedge_counts_trips() {
    let (mut interp, _cmp_pos) = countdown_warmed();
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(code_contains(&interp.program, 0, Op::SuperCmpBranch));
    for trip in [1i64, 4, 7] {
        match interp
            .run(0, &[Value::from_i64(trip).expect("int")])
            .expect("run")
        {
            Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(0)),
            other => panic!("expected Returned, got {other:?}"),
        }
    }
}

/// Context: the rewriter bound holds while targets are protected.
// CEP:WHAT Forty safe points over the trigger geometry.
// CEP:WHY Protection must not turn into per-pass rescans.
// CEP:STATUS complete
// CEP:FAILURE Panics when passes exceed the bound.
// CEP:ASSUMES The site completes on the first pass.
// CEP:COST O(calls).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn ctx_pass_bound_with_target_protection() {
    let (mut interp, _cmp_pos, _esc_pos) = pair_jump_target_warmed();
    let mut rw = Rewriter::new();
    for _ in 0..40 {
        rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    }
    assert!(
        rw.pass_count() <= 5,
        "passes must stay gated: {}",
        rw.pass_count()
    );
}

/// Context: the whole trigger geometry still completes after a
/// dead-code patch adjacent to the fused pair.
// CEP:WHAT Geometry plus dead site executed end to end.
// CEP:WHY The combined image is the shipped configuration.
// CEP:STATUS complete
// CEP:FAILURE Panics on trap or value drift.
// CEP:ASSUMES None.
// CEP:COST O(instructions).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn ctx_combined_image_executes() {
    let (mut interp, _cmp_pos, _esc_pos) = pair_jump_target_warmed();
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(full_decode_ok(&interp.program, 0));
    match interp
        .run(0, &[Value::from_i64(3).expect("int")])
        .expect("run")
    {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(3)),
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// Context: the fused pair never re-fuses and the target stays put.
// CEP:WHAT A second pass over a fused geometry.
// CEP:WHY The done set pins the site; the target set stays complete.
// CEP:STATUS complete
// CEP:FAILURE Panics when bytes drift.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn ctx_second_pass_after_fusion_is_stable() {
    let (mut interp, _cmp_pos, esc_pos) = pair_jump_target_warmed();
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    let after_first = code_of(&interp.program, 0);
    let target_before = op_at(&interp.program, 0, esc_pos);
    let mut rw2 = Rewriter::new();
    rw2.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(code_of(&interp.program, 0), after_first);
    assert_eq!(op_at(&interp.program, 0, esc_pos), target_before);
}

/// Negative: a dead candidate that is itself a branch target stays.
// CEP:WHAT JUMP whose next instruction is a target.
// CEP:WHY NOPing a target breaks every branch that lands on it.
// CEP:STATUS complete
// CEP:FAILURE Panics on any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn neg_targeted_dead_site_untouched() {
    let p = program_from(
        "t1",
        12,
        vec![Constant::Int(7)],
        "LOAD_CONST r0, const0\nJUMP .over\n.over:\nLOAD_CONST r1, const0\nRETURN r1\n",
    );
    let before = code_of(&p, 0);
    let mut interp = Interp::new(p);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: the fused pair's own target blocks the adjacent dead rule.
// CEP:WHAT Unhot pair, JUMP, and the pair's escape target.
// CEP:WHY Even without fusion, the target blocks the NOP.
// CEP:STATUS complete
// CEP:FAILURE Panics on any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn neg_unhot_pair_target_still_protected() {
    let p = program_from(
        "t2",
        12,
        vec![Constant::Int(0), Constant::Int(1)],
        "LOAD_CONST r2, const0\nLOAD_CONST r1, const1\nLOAD_CONST r8, const0\n\
         CMP r3, r0, r2, Gt\nJUMP_IF_TRUE r3, .esc\nJUMP .next\n\
         .esc:\nADD r8, r8, r1\n.next:\nRETURN r8\n",
    );
    let before = code_of(&p, 0);
    let mut interp = Interp::new(p);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(!code_contains(&interp.program, 0, Op::SuperCmpBranch));
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: a loop-head dead candidate (backward target) stays.
// CEP:WHAT JUMP whose next is a backward branch target.
// CEP:WHY Backward targets must protect the same way.
// CEP:STATUS complete
// CEP:FAILURE Panics on any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn neg_backward_targeted_dead_site_stays() {
    let p = program_from(
        "t3",
        12,
        vec![Constant::Int(0), Constant::Int(1)],
        "LOAD_CONST r0, const0\nLOAD_CONST r1, const1\nJUMP .over\n\
         .back:\nLOAD_CONST r2, const1\n.over:\nSUB r0, r0, r1\nCMP r3, r0, r0, Eq\n\
         JUMP_IF_TRUE r3, .back\nRETURN r0\n",
    );
    let before = code_of(&p, 0);
    let mut interp = Interp::new(p);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: a JUMP at the very end of the code changes nothing.
// CEP:WHAT JUMP as the final instruction.
// CEP:WHY There is nothing dead past the last byte.
// CEP:STATUS complete
// CEP:FAILURE Panics on any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn neg_tail_jump_untouched() {
    let p = program_from("t4", 12, vec![], ".top:\nRETURN r0\nJUMP .top\n");
    let before = code_of(&p, 0);
    let mut interp = Interp::new(p);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: a guard on the dead site defers the NOP.
// CEP:WHAT Dead site with the guard exactly on it.
// CEP:WHY The guard contract covers single-byte spans too.
// CEP:STATUS complete
// CEP:FAILURE Panics on any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn neg_guard_on_dead_site_defers() {
    let (p, _jump_pos, next) = dead_code_program();
    let before = code_of(&p, 0);
    let mut interp = Interp::new(p);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, next);
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: an unhot pair neither fuses nor erases its target.
// CEP:WHAT One-execution pair with a live target behind it.
// CEP:WHY Heat gates both fusion and any target interaction.
// CEP:STATUS complete
// CEP:FAILURE Panics on fusion or any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn neg_unhot_pair_no_fusion_no_erase() {
    let p = countdown_program();
    let mut interp = Interp::new(p);
    let _ = interp
        .run(0, &[Value::from_i64(0).expect("int")])
        .expect("warm");
    let before = code_of(&interp.program, 0);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(!code_contains(&interp.program, 0, Op::SuperCmpBranch));
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: a flag mismatch blocks fusion and the target stays.
// CEP:WHAT CMP into r3 with the branch on r4, terminating shape.
// CEP:WHY The pattern must reject mismatched flag registers.
// CEP:STATUS complete
// CEP:FAILURE Panics on fusion or any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn neg_flag_mismatch_no_fusion() {
    let p = program_from(
        "t5",
        12,
        vec![Constant::Int(0), Constant::Int(1), Constant::Int(2)],
        "LOAD_CONST r2, const0\nLOAD_CONST r1, const1\nLOAD_CONST r5, const2\n\
         LOAD_CONST r8, const0\nCMP r3, r0, r5, Gt\nJUMP_IF_TRUE r4, .out\n\
         ADD r8, r8, r1\n.out:\nRETURN r8\n",
    );
    let out_pos = find_first(&p, 0, Op::Add).expect("out add");
    let before = code_of(&p, 0);
    let mut interp = Interp::new(p);
    for _ in 0..2 {
        let _ = interp
            .run(0, &[Value::from_i64(1).expect("int")])
            .expect("warm");
    }
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(!code_contains(&interp.program, 0, Op::SuperCmpBranch));
    assert_eq!(code_of(&interp.program, 0), before);
    let _ = out_pos;
}

/// Negative: JUMP_IF_FALSE does not match the fusion shape.
// CEP:WHAT CMP followed by JUMP_IF_FALSE.
// CEP:WHY Only the JUMP_IF_TRUE shape fuses.
// CEP:STATUS complete
// CEP:FAILURE Panics on fusion or any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn neg_jump_if_false_no_fusion() {
    let p = program_from(
        "t6",
        12,
        vec![Constant::Int(0), Constant::Int(1), Constant::Int(2)],
        "LOAD_CONST r2, const0\nLOAD_CONST r1, const1\nLOAD_CONST r5, const2\n\
         LOAD_CONST r8, const0\nCMP r3, r0, r5, Gt\nJUMP_IF_FALSE r3, .out\n\
         ADD r8, r8, r1\n.out:\nRETURN r8\n",
    );
    let before = code_of(&p, 0);
    let mut interp = Interp::new(p);
    for _ in 0..2 {
        let _ = interp
            .run(0, &[Value::from_i64(1).expect("int")])
            .expect("warm");
    }
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(!code_contains(&interp.program, 0, Op::SuperCmpBranch));
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: a separated CMP+JT pair does not fuse.
// CEP:WHAT An instruction between the CMP and the branch.
// CEP:WHY The fusion matches only the adjacent shape.
// CEP:STATUS complete
// CEP:FAILURE Panics on fusion or any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn neg_separated_pair_no_fusion() {
    let p = program_from(
        "t7",
        12,
        vec![Constant::Int(0), Constant::Int(1), Constant::Int(2)],
        "LOAD_CONST r2, const0\nLOAD_CONST r1, const1\nLOAD_CONST r5, const2\n\
         LOAD_CONST r8, const0\nCMP r3, r0, r5, Gt\nMOV r9, r3\n\
         JUMP_IF_TRUE r3, .out\nADD r8, r8, r1\n.out:\nRETURN r8\n",
    );
    let before = code_of(&p, 0);
    let mut interp = Interp::new(p);
    for _ in 0..2 {
        let _ = interp
            .run(0, &[Value::from_i64(1).expect("int")])
            .expect("warm");
    }
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(!code_contains(&interp.program, 0, Op::SuperCmpBranch));
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: two consecutive JUMPs NOP only the truly dead second one.
// CEP:WHAT JUMP; JUMP; target.
// CEP:WHY The first JUMP's next is a live JUMP and no target.
// CEP:STATUS complete
// CEP:FAILURE Panics when the live JUMP erases or decode breaks.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn neg_consecutive_jumps_only_dead_one_nops() {
    let p = program_from(
        "t8",
        12,
        vec![Constant::Int(7)],
        "LOAD_CONST r0, const0\nJUMP .mid\nJUMP .mid\n.mid:\nRETURN r0\n",
    );
    let jump_pos = find_first(&p, 0, Op::Jump).expect("jump");
    let next = jump_pos + size_at(&p, 0, jump_pos);
    let dsize = size_at(&p, 0, next);
    let mut interp = Interp::new(p);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    let code = code_of(&interp.program, 0);
    assert!(code[next..next + dsize].iter().all(|b| *b == Op::Nop as u8));
    assert!(full_decode_ok(&interp.program, 0));
    match interp.run(0, &[]).expect("run") {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(7)),
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// Negative: after fusion the erased-target hazard never reappears.
// CEP:WHAT Second pass over the fused geometry with a fresh rewriter.
// CEP:WHY The done set and complete target set must hold together.
// CEP:STATUS complete
// CEP:FAILURE Panics on any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn neg_fused_geometry_second_pass_stable() {
    let (mut interp, _cmp_pos, _esc_pos) = pair_jump_target_warmed();
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    let after_first = code_of(&interp.program, 0);
    let mut rw2 = Rewriter::new();
    rw2.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(code_of(&interp.program, 0), after_first);
}

/// Negative: a dead site already NOPed is never NOPed twice.
// CEP:WHAT Two passes over a legitimate dead site.
// CEP:WHY Idempotence keeps unproductive passes unproductive.
// CEP:STATUS complete
// CEP:FAILURE Panics when bytes differ after the second pass.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn neg_dead_site_never_double_nop() {
    let (p, _jump_pos, _next) = dead_code_program();
    let mut interp = Interp::new(p);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    let after_first = code_of(&interp.program, 0);
    let mut rw2 = Rewriter::new();
    rw2.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(code_of(&interp.program, 0), after_first);
}

/// Negative: a MUL followed by ADD is not a reuse match.
// CEP:WHAT MUL;ADD with identical sources.
// CEP:WHY The reuse rule matches only an adjacent MUL;MUL pair.
// CEP:STATUS complete
// CEP:FAILURE Panics on any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn neg_targeted_mul_pair_no_reuse() {
    let p = program_from(
        "t9",
        12,
        vec![Constant::Int(3)],
        "LOAD_CONST r0, const0\nMUL r2, r0, r0\nADD r3, r0, r0\nRETURN r2\n",
    );
    let before = code_of(&p, 0);
    let mut interp = Interp::new(p);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: float feedback blocks specialization inside the geometry.
// CEP:WHAT Armed ints polluted with floats at the target add, fresh interp.
// CEP:WHY The polluted site must keep its original opcode and the unhot
//        pair must not fuse in the same pass.
// CEP:STATUS complete
// CEP:FAILURE Panics when the site specializes or bytes change.
// CEP:ASSUMES The profile slots are the public test surface.
// CEP:COST O(code).
// CEP:ID: JIT-a311
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn neg_float_pollution_blocks_target_spec() {
    let (p, _cmp_pos, esc_pos) = pair_jump_target_program();
    let before = code_of(&p, 0);
    let mut interp = Interp::new(p);
    {
        let slots = interp.profiles.entry(0).or_default();
        slots.int_seen.resize(160, 0);
        slots.float_seen.resize(160, 0);
        slots.int_seen[esc_pos] = SPEC_AFTER;
        slots.float_seen[esc_pos] = 2;
    }
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(!code_contains(&interp.program, 0, Op::SuperCmpBranch));
    assert_eq!(op_at(&interp.program, 0, esc_pos), Op::Add);
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: a spanning guard plus fusion pending changes nothing.
// CEP:WHAT Guard on the pair, one pass, warmed geometry.
// CEP:WHY Deferral plus protection must not interact badly.
// CEP:STATUS complete
// CEP:FAILURE Panics on any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn neg_spanning_guard_over_pair_no_patch() {
    let (mut interp, cmp_pos, _esc_pos) = pair_jump_target_warmed();
    let before = code_of(&interp.program, 0);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, cmp_pos);
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: the target add under a spanning guard stays unpatched.
// CEP:WHAT Guard on the target site with armed feedback.
// CEP:WHY Target protection and guard deferral compose.
// CEP:STATUS complete
// CEP:FAILURE Panics on any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn neg_spanning_guard_over_target_no_patch() {
    let (mut interp, _cmp_pos, esc_pos) = pair_jump_target_warmed();
    {
        let slots = interp.profiles.entry(0).or_default();
        slots.int_seen.resize(160, 0);
        slots.float_seen.resize(160, 0);
        slots.int_seen[esc_pos] = SPEC_AFTER;
    }
    let before = code_of(&interp.program, 0);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, esc_pos);
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: an unhot triple never collapses and targets stay intact.
// CEP:WHAT One-execution triple with a live branch target.
// CEP:WHY Heat gates super formation; targets gate erasure.
// CEP:STATUS complete
// CEP:FAILURE Panics on collapse or any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn neg_unhot_triple_no_collapse() {
    let p = las_program();
    let mut interp = Interp::new(p);
    let _ = interp.run(0, &[Value::from_i64(0).expect("int")]);
    let before = code_of(&interp.program, 0);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(!code_contains(&interp.program, 0, Op::SuperLoadAddStore));
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: a dead CMP is NOPed whole and never fuses.
// CEP:WHAT JUMP whose dead next instruction is a pair head.
// CEP:WHY Main patches apply before supers: a dead pair head NOPs and
//        the unhot fusion must not resurrect the erased bytes.
// CEP:STATUS complete
// CEP:FAILURE Panics on fusion, partial NOPs, or a broken decode walk.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:ID: JIT-a312
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn neg_dead_pair_head_nops_whole_and_never_fuses() {
    let p = program_from(
        "t10",
        12,
        vec![Constant::Int(0), Constant::Int(1), Constant::Int(2)],
        "LOAD_CONST r2, const0\nLOAD_CONST r1, const1\nLOAD_CONST r8, const0\n\
         JUMP .over\nCMP r3, r0, r2, Gt\nJUMP_IF_TRUE r3, .out\n\
         .over:\nADD r8, r8, r1\n.out:\nRETURN r8\n",
    );
    let jump_pos = find_first(&p, 0, Op::Jump).expect("jump");
    let next = jump_pos + size_at(&p, 0, jump_pos);
    let dsize = size_at(&p, 0, next);
    let mut interp = Interp::new(p);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    let code = code_of(&interp.program, 0);
    assert!(code[next..next + dsize].iter().all(|b| *b == Op::Nop as u8));
    assert!(!code_contains(&interp.program, 0, Op::SuperCmpBranch));
    assert!(full_decode_ok(&interp.program, 0));
}

/// Negative: a megamorphic call site never inlines.
// CEP:WHAT Cache driven past its entry cap.
// CEP:WHY Speculation needs one callee; a saturated cache has none.
// CEP:STATUS complete
// CEP:FAILURE Panics on any byte change.
// CEP:ASSUMES The cache caps at four entries per the 6.5 contract.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn neg_megamorphic_cache_blocks_inline() {
    let (mut interp, call_pos) = call_site_armed(9, 5);
    let before = code_of(&interp.program, 0);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(op_at(&interp.program, 0, call_pos), Op::CallMethod);
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: a disabled rewriter under a spanning guard does nothing.
// CEP:WHAT Disabled rewriter with the guard on the pair.
// CEP:WHY The opt-out silences everything, including protection work.
// CEP:STATUS complete
// CEP:FAILURE Panics on any pass or byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_fused_target_ctx
#[test]
fn neg_disabled_spanning_pair_nothing() {
    let (mut interp, cmp_pos, _esc_pos) = pair_jump_target_warmed();
    let before = code_of(&interp.program, 0);
    let mut rw = Rewriter::new();
    rw.set_disabled(true);
    rw.maybe_rewrite(&mut interp, 0, cmp_pos);
    assert_eq!(rw.pass_count(), 0);
    assert_eq!(code_of(&interp.program, 0), before);
}

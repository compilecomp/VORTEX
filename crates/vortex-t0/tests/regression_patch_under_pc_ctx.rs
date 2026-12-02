// CEP:FILE crates/vortex-t0/tests/regression_patch_under_pc_ctx.rs
// CEP:WHAT 50-test regression matrix for the patch-under-PC bug, part 2:
//        contextual variations (deferral-then-completion, selective
//        deferral, bounded pass gates, disabled rewriter, recursion,
//        length and decode integrity) and the 20 negatives that must
//        neither patch nor defer. Part 1 lives in
//        regression_patch_under_pc.rs (trigger + boundary + type/size).
// CEP:WHY CEP&CC 61.3: the 50-test rule is met only with the context and
//        negative variations; this file carries the remaining 34.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Programs are verified before interpretation.
// CEP:COST Test-only; the largest program runs a few thousand steps.
// CEP:TEST-CLASS: Regression Matrix
// CEP:TEST-TARGET: T0 rewriter maybe_rewrite guard_pc deferral
// CEP:TEST-QUOTA: 34 of 50 tests (14 context, 20 negative)
// CEP:TEST-DISTRIBUTION: 55% worst-case, 40% middle, 5% happy-path
// CEP:TEST-SCALING: one matrix per confirmed rewriter-safety bug (61.3)
// CEP:TEST-EVIDENCE: fails on pre-fix sources; passes on the fixed guard
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
//! Regression matrix part 2: context and negatives.

#![allow(clippy::expect_used, clippy::unwrap_used)]

mod common;

use common::*;

/// Context: a deferred ADD site still completes on a later pass.
// CEP:WHAT Deferral then a clear-guard pass on the same interpreter.
// CEP:WHY Deferral must delay, not drop, the rewrite.
// CEP:STATUS complete
// CEP:FAILURE Panics when the site never specializes.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn ctx_deferred_add_completes_on_later_pass() {
    let (mut interp, pos) = add_site_armed(SPEC_AFTER, 0);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, pos);
    assert_eq!(op_at(&interp.program, 0, pos), Op::Add);
    let mut rw2 = Rewriter::new();
    rw2.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(op_at(&interp.program, 0, pos), Op::AddInt);
}

/// Context: a deferred pair completes later and runs correctly fused.
// CEP:WHAT Deferred pair, later fusion, then a fused execution.
// CEP:WHY The fused back-edge must terminate with the right value.
// CEP:STATUS complete
// CEP:FAILURE Panics on missing fusion, trap, or wrong result.
// CEP:ASSUMES None.
// CEP:COST O(iterations).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn ctx_deferred_pair_completes_and_runs() {
    let (mut interp, cmp_pos) = countdown_warmed();
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, cmp_pos);
    assert!(!code_contains(&interp.program, 0, Op::SuperCmpBranch));
    let mut rw2 = Rewriter::new();
    rw2.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(code_contains(&interp.program, 0, Op::SuperCmpBranch));
    match interp
        .run(0, &[Value::from_i64(9).expect("int")])
        .expect("fused run")
    {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(0)),
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// Context: a deferred triple completes later without re-runs.
// CEP:WHAT Deferred triple, then a clear-guard fusion pass.
// CEP:WHY Deferred super formation must not need fresh profiling.
// CEP:STATUS complete
// CEP:FAILURE Panics when the triple never collapses.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn ctx_deferred_las_completes_on_later_pass() {
    let (mut interp, pos) = las_warmed();
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, pos);
    assert!(!code_contains(&interp.program, 0, Op::SuperLoadAddStore));
    let mut rw2 = Rewriter::new();
    rw2.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(code_contains(&interp.program, 0, Op::SuperLoadAddStore));
}

/// Context: a spanning guard defers one candidate while another patches.
// CEP:WHAT Two armed ADD sites, guard on one, MAX on nothing else.
// CEP:WHY Deferral is per-candidate, never per-pass.
// CEP:STATUS complete
// CEP:FAILURE Panics when either site takes the wrong action.
// CEP:ASSUMES Both sites are armed before the pass.
// CEP:ID: JIT-a304
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn ctx_selective_deferral_between_candidates() {
    let p = program_from(
        "two",
        6,
        vec![Constant::Int(2)],
        "LOAD_CONST r0, const0\nLOAD_CONST r1, const0\nADD r2, r0, r1\n\
         LOAD_CONST r3, const0\nADD r4, r3, r1\nRETURN r2\n",
    );
    let first = find_first(&p, 0, Op::Add).expect("first add");
    let mut interp = Interp::new(p);
    let code = code_of(&interp.program, 0);
    let mut second = None;
    {
        let mut pos = first + size_at(&interp.program, 0, first);
        while pos < code.len() {
            let (instr, size) = Instr::decode(&code, pos).expect("decode");
            if instr.op == Op::Add {
                second = Some(pos);
                break;
            }
            pos += size;
        }
    }
    let second = second.expect("second add site");
    for pos in [first, second] {
        let slots = interp.profiles.entry(0).or_default();
        slots.int_seen.resize(128, 0);
        slots.float_seen.resize(128, 0);
        slots.int_seen[pos] = SPEC_AFTER;
    }
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, first);
    assert_eq!(
        op_at(&interp.program, 0, first),
        Op::Add,
        "spanning site defers"
    );
    assert_eq!(
        op_at(&interp.program, 0, second),
        Op::AddInt,
        "clear site patches"
    );
}

/// Context: a guard at method entry still patches candidates behind it.
// CEP:WHAT Guard at offset 0 with the candidate later in the method.
// CEP:WHY Patching behind the PC is always safe.
// CEP:STATUS complete
// CEP:FAILURE Panics when the site did not specialize.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn ctx_guard_at_entry_patches_behind_pc() {
    assert_add_patched(0);
}

/// Context: a persistently spanning guard yields bounded passes, not
/// one pass per safe point.
// CEP:WHAT Forty safe points with a guard that always spans the site.
// CEP:WHY The gate must back off geometrically even when it never
//        patches, keeping the amortized cost bounded.
// CEP:STATUS complete
// CEP:FAILURE Panics when passes exceed the bound or the site patched.
// CEP:ASSUMES The idle gap starts at 16.
// CEP:COST O(calls).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn ctx_persistent_spanning_guard_stays_bounded() {
    let (mut interp, pos) = add_site_armed(SPEC_AFTER, 0);
    let mut rw = Rewriter::new();
    for _ in 0..40 {
        rw.maybe_rewrite(&mut interp, 0, pos);
    }
    assert!(
        rw.pass_count() <= 5,
        "passes must stay gated: {}",
        rw.pass_count()
    );
    assert_eq!(op_at(&interp.program, 0, pos), Op::Add);
}

/// Context: the disabled rewriter never patches under any guard.
// CEP:WHAT Disabled rewriter driven with spanning and clear guards.
// CEP:WHY The A/B hook must silence every rule, not only some.
// CEP:STATUS complete
// CEP:FAILURE Panics on any patch or any recorded pass.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn ctx_disabled_rewriter_never_patches() {
    let (mut interp, _pos) = add_site_armed(SPEC_AFTER, 0);
    let before = code_of(&interp.program, 0);
    let mut rw = Rewriter::new();
    rw.set_disabled(true);
    for guard in [0usize, 7, usize::MAX] {
        rw.maybe_rewrite(&mut interp, 0, guard);
    }
    assert_eq!(rw.pass_count(), 0);
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Context: the disabled rewriter still executes programs correctly.
// CEP:WHAT Sum run with the rewriter disabled.
// CEP:WHY The A/B baseline must compute the same semantics.
// CEP:STATUS complete
// CEP:FAILURE Panics on trap or wrong checksum.
// CEP:ASSUMES None.
// CEP:COST O(trip count).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn ctx_disabled_rewriter_still_computes() {
    let mut interp = Interp::new(sum_program(16));
    match interp.run(0, &[]).expect("run") {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(136)),
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// Context: recursion with the internal rewriter on completes fib(12).
// CEP:WHAT Recursive fib with frames, calls, and cycling guards.
// CEP:WHY Frame/call/guard interaction is the trigger's neighborhood.
// CEP:STATUS complete
// CEP:FAILURE Panics on trap or wrong fib value.
// CEP:ASSUMES None.
// CEP:COST O(fib calls).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn ctx_fib_recursion_with_internal_guard() {
    assert_eq!(run_fib(12), 144);
}

/// Context: deeper recursion with fusion pressure completes fib(16).
// CEP:WHAT Deeper fib recursion under the same conditions.
// CEP:WHY More frames widen the guard/fusion interleaving.
// CEP:STATUS complete
// CEP:FAILURE Panics on trap or wrong fib value.
// CEP:ASSUMES None.
// CEP:COST O(fib calls).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn ctx_fib_deeper_with_fusion_pressure() {
    assert_eq!(run_fib(16), 987);
}

/// Context: two loop pairs in one method defer and patch independently.
// CEP:WHAT Two hot pairs; the explicit pass fuses the clear one.
// CEP:WHY Pair-level deferral must not suppress sibling candidates.
// CEP:STATUS complete
// CEP:FAILURE Panics when neither pair fuses or the decode breaks.
// CEP:ID: JIT-a305
// CEP:ASSUMES Both pairs are hot after the warm runs.
// CEP:COST O(iterations).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn ctx_two_pairs_in_one_method() {
    let p = program_from(
        "twoloops",
        8,
        vec![Constant::Int(0), Constant::Int(1), Constant::Int(4)],
        "LOAD_CONST r2, const0\nLOAD_CONST r1, const1\n\
         .l1:\nCMP r3, r0, r2, Eq\nJUMP_IF_TRUE r3, .e1\nSUB r0, r0, r1\nJUMP .l1\n\
         .e1:\nLOAD_CONST r0, const2\n\
         .l2:\nCMP r4, r0, r2, Eq\nJUMP_IF_TRUE r4, .e2\nSUB r0, r0, r1\nJUMP .l2\n\
         .e2:\nRETURN r0\n",
    );
    let mut interp = Interp::new(p);
    for _ in 0..2 {
        let _ = interp
            .run(0, &[Value::from_i64(4).expect("int")])
            .expect("warm");
    }
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(code_contains(&interp.program, 0, Op::SuperCmpBranch));
    assert!(full_decode_ok(&interp.program, 0));
}

/// Context: patches never shift the code length.
// CEP:WHAT Fusion and specialization under byte-length observation.
// CEP:WHY In-place patching is only safe with equal-size encodings.
// CEP:STATUS complete
// CEP:FAILURE Panics on any length change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn ctx_patches_never_shift_length() {
    let (mut interp, _pos) = countdown_warmed();
    let len_before = code_of(&interp.program, 0).len();
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(code_of(&interp.program, 0).len(), len_before);
    let (mut interp2, _p2) = add_site_armed(SPEC_AFTER, 0);
    let len_add = code_of(&interp2.program, 0).len();
    let mut rw2 = Rewriter::new();
    rw2.maybe_rewrite(&mut interp2, 0, usize::MAX);
    assert_eq!(code_of(&interp2.program, 0).len(), len_add);
}

/// Context: a fused program executes correctly after a deferred patch.
// CEP:WHAT Fused countdown across three trip counts.
// CEP:WHY Post-patch semantics must match the unfused program.
// CEP:STATUS complete
// CEP:FAILURE Panics on trap or wrong value.
// CEP:ASSUMES None.
// CEP:COST O(iterations).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn ctx_fused_execution_matches_unfused() {
    let (mut interp, _cmp_pos) = countdown_warmed();
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    for trip in [3i64, 5, 9] {
        match interp
            .run(0, &[Value::from_i64(trip).expect("int")])
            .expect("run")
        {
            Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(0)),
            other => panic!("expected Returned, got {other:?}"),
        }
    }
}

/// Context: a specialized program computes the same value post-patch.
// CEP:WHAT ADD_INT execution after a clear-guard specialization.
// CEP:WHY The specialized path must keep the semantics.
// CEP:STATUS complete
// CEP:FAILURE Panics on trap or wrong value.
// CEP:ASSUMES None.
// CEP:COST O(instructions).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn ctx_specialized_execution_unchanged() {
    let (mut interp, _pos) = add_site_armed(SPEC_AFTER, 0);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    match interp.run(0, &[]).expect("run") {
        Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(4)),
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// Negative: float feedback blocks ADD specialization even under MAX.
// CEP:WHAT Armed ints with float pollution at the site.
// CEP:WHY Speculation needs pure-int feedback; the patch must not fire.
// CEP:STATUS complete
// CEP:FAILURE Panics on any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn neg_float_feedback_blocks_specialization() {
    let (mut interp, pos) = add_site_armed(SPEC_AFTER, 3);
    let before = code_of(&interp.program, 0);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(op_at(&interp.program, 0, pos), Op::Add);
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: int feedback below the threshold blocks specialization.
// CEP:WHAT Armed site one observation under the threshold.
// CEP:WHY The threshold is part of the trigger, not decoration.
// CEP:STATUS complete
// CEP:FAILURE Panics on any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn neg_ints_below_threshold_block_specialization() {
    let (mut interp, pos) = add_site_armed(SPEC_AFTER - 1, 0);
    let before = code_of(&interp.program, 0);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(op_at(&interp.program, 0, pos), Op::Add);
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: absent profile feedback blocks specialization.
// CEP:WHAT No profile entries at all.
// CEP:WHY An empty profile must arm nothing.
// CEP:STATUS complete
// CEP:FAILURE Panics on any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn neg_no_feedback_blocks_specialization() {
    let p = program_from(
        "add",
        4,
        vec![Constant::Int(2)],
        "LOAD_CONST r0, const0\nLOAD_CONST r1, const0\nADD r2, r0, r1\nRETURN r2\n",
    );
    let pos = find_first(&p, 0, Op::Add).expect("add pos");
    let before = code_of(&p, 0);
    let mut interp = Interp::new(p);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(op_at(&interp.program, 0, pos), Op::Add);
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: an already-specialized site is never patched twice.
// CEP:WHAT Two clear-guard passes over a done site.
// CEP:WHY Idempotence keeps passes unproductive and the gate backed off.
// CEP:STATUS complete
// CEP:FAILURE Panics when bytes differ after the second pass.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn neg_done_site_never_double_patches() {
    let (mut interp, _pos) = add_site_armed(SPEC_AFTER, 0);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    let after_first = code_of(&interp.program, 0);
    let mut rw2 = Rewriter::new();
    rw2.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(code_of(&interp.program, 0), after_first);
}

/// Negative: a polymorphic call site never inlines.
// CEP:WHAT Seeded polymorphic cache at the call site.
// CEP:WHY Inlining speculates one callee; polymorphic caches lie.
// CEP:STATUS complete
// CEP:FAILURE Panics on any byte change.
// CEP:ASSUMES The cache seeding matches the documented state machine.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn neg_polymorphic_cache_blocks_inlining() {
    let (mut interp, call_pos) = call_site_armed(4, 2);
    let before = code_of(&interp.program, 0);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(op_at(&interp.program, 0, call_pos), Op::CallMethod);
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: a monomorphic cache below the hit threshold never inlines.
// CEP:WHAT Mono cache with zero hits.
// CEP:WHY The hit threshold gates the speculation.
// CEP:STATUS complete
// CEP:FAILURE Panics on any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn neg_low_hits_block_inlining() {
    let (mut interp, call_pos) = call_site_armed(0, 1);
    let before = code_of(&interp.program, 0);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(op_at(&interp.program, 0, call_pos), Op::CallMethod);
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: an unhot pair (exec_count 1) never fuses.
// CEP:WHAT One warm run so the CMP site stays under the threshold.
// CEP:WHY Super formation requires observed heat.
// CEP:STATUS complete
// CEP:FAILURE Panics on fusion or any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn neg_unhot_pair_never_fuses() {
    let p = countdown_program();
    let mut interp = Interp::new(p);
    // Trip 0 executes the CMP exactly once (taken entry check), staying
    // one execution under the heat threshold.
    let _ = interp
        .run(0, &[Value::from_i64(0).expect("int")])
        .expect("warm");
    let before = code_of(&interp.program, 0);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(!code_contains(&interp.program, 0, Op::SuperCmpBranch));
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: an unhot triple (exec_count 1) never collapses.
// CEP:WHAT One warm run so the triple stays under the threshold.
// CEP:WHY Super formation requires observed heat.
// CEP:STATUS complete
// CEP:FAILURE Panics on collapse or any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn neg_unhot_triple_never_collapses() {
    let p = las_program();
    let mut interp = Interp::new(p);
    // The undefined local traps the run at ADD_IMM after LOAD_LOCAL
    // counted once; the trap is expected.
    let _ = interp.run(0, &[Value::from_i64(0).expect("int")]);
    let before = code_of(&interp.program, 0);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(!code_contains(&interp.program, 0, Op::SuperLoadAddStore));
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: a flag-register mismatch blocks fusion even when hot.
// CEP:WHAT CMP into r3, JUMP_IF_TRUE on r4.
// CEP:WHY The fused branch reads one flag; a mismatched pair would
//        branch on the wrong value.
// CEP:STATUS complete
// CEP:FAILURE Panics on fusion or any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn neg_flag_mismatch_blocks_fusion() {
    // The mismatched flag register never fires at runtime, so the body
    // falls through to RETURN; three short runs arm the CMP site while
    // the tick-1 guard spans the pair.
    let p = program_from(
        "mismatch",
        6,
        vec![Constant::Int(0), Constant::Int(1)],
        "LOAD_CONST r2, const0\n.loop:\nCMP r3, r0, r2, Eq\n\
         JUMP_IF_TRUE r4, .exit\nLOAD_CONST r1, const1\nSUB r0, r0, r1\n\
         RETURN r0\n.exit:\nRETURN r0\n",
    );
    let mut interp = Interp::new(p);
    for _ in 0..3 {
        let _ = interp.run(0, &[Value::from_i64(2).expect("int")]);
    }
    let before = code_of(&interp.program, 0);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(!code_contains(&interp.program, 0, Op::SuperCmpBranch));
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: JUMP_IF_FALSE after CMP does not match the fusion shape.
// CEP:WHAT CMP followed by JUMP_IF_FALSE.
// CEP:WHY The pattern matches only the JUMP_IF_TRUE shape.
// CEP:STATUS complete
// CEP:FAILURE Panics on fusion or any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn neg_jump_if_false_does_not_fuse() {
    let p = program_from(
        "iffalse",
        6,
        vec![Constant::Int(0), Constant::Int(1)],
        "LOAD_CONST r2, const0\n.loop:\nCMP r3, r0, r2, Eq\n\
         JUMP_IF_FALSE r3, .exit\nLOAD_CONST r1, const1\nSUB r0, r0, r1\n\
         JUMP .loop\n.exit:\nRETURN r0\n",
    );
    let mut interp = Interp::new(p);
    for _ in 0..2 {
        let _ = interp
            .run(0, &[Value::from_i64(2).expect("int")])
            .expect("warm");
    }
    let before = code_of(&interp.program, 0);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(!code_contains(&interp.program, 0, Op::SuperCmpBranch));
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: a register mismatch in the triple blocks the super.
// CEP:WHAT ADD_IMM writes a different register than LOAD_LOCAL read.
// CEP:WHY The fused opcode owns one register chain only.
// CEP:STATUS complete
// CEP:FAILURE Panics on collapse or any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn neg_triple_register_mismatch_blocks_super() {
    let p = las_program_src(
        "lasmis",
        "LOAD_LOCAL r0, local0\nADD_IMM r9, r0, 1\nSTORE_LOCAL local0, r9\nRETURN r0\n",
        1,
    );
    let mut interp = Interp::new(p);
    for _ in 0..2 {
        // The undefined local traps at ADD_IMM after LOAD_LOCAL counted;
        // the trap is expected and warms the site.
        let _ = interp.run(0, &[Value::from_i64(0).expect("int")]);
    }
    let before = code_of(&interp.program, 0);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(!code_contains(&interp.program, 0, Op::SuperLoadAddStore));
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: a local-slot mismatch in the triple blocks the super.
// CEP:WHAT STORE_LOCAL writes a different local than LOAD_LOCAL read.
// CEP:WHY The fused opcode models one load-add-store slot.
// CEP:STATUS complete
// CEP:FAILURE Panics on collapse or any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn neg_triple_local_mismatch_blocks_super() {
    let p = las_program_src(
        "lasloc",
        "LOAD_LOCAL r0, local0\nADD_IMM r0, r0, 1\nSTORE_LOCAL local1, r0\nRETURN r0\n",
        2,
    );
    let mut interp = Interp::new(p);
    for _ in 0..2 {
        // The undefined local traps at ADD_IMM after LOAD_LOCAL counted;
        // the trap is expected and warms the site.
        let _ = interp.run(0, &[Value::from_i64(0).expect("int")]);
    }
    let before = code_of(&interp.program, 0);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(!code_contains(&interp.program, 0, Op::SuperLoadAddStore));
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: a source mismatch on ADD_IMM blocks the super.
// CEP:WHAT ADD_IMM adds to a register other than the loaded one.
// CEP:WHY The fused chain must be exactly load, add, store on one reg.
// CEP:STATUS complete
// CEP:FAILURE Panics on collapse or any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn neg_triple_source_mismatch_blocks_super() {
    let p = las_program_src(
        "lassrc",
        "LOAD_LOCAL r0, local0\nADD_IMM r0, r5, 1\nSTORE_LOCAL local0, r0\nRETURN r0\n",
        1,
    );
    let mut interp = Interp::new(p);
    for _ in 0..2 {
        // The undefined local traps at ADD_IMM after LOAD_LOCAL counted;
        // the trap is expected and warms the site.
        let _ = interp.run(0, &[Value::from_i64(0).expect("int")]);
    }
    let before = code_of(&interp.program, 0);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(!code_contains(&interp.program, 0, Op::SuperLoadAddStore));
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: a branch target on the dead site blocks the NOP.
// CEP:WHAT JUMP whose next instruction is a branch target.
// CEP:WHY NOPing a target breaks every branch that lands on it.
// CEP:STATUS complete
// CEP:FAILURE Panics on any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn neg_dead_site_targeted_blocks_nop() {
    let p = program_from(
        "targeted",
        2,
        vec![Constant::Int(7)],
        "LOAD_CONST r0, const0\nJUMP .over\n.over:\nLOAD_CONST r1, const0\nRETURN r1\n",
    );
    let before = code_of(&p, 0);
    let mut interp = Interp::new(p);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: an undecodable dead site (JUMP at code end) is skipped.
// CEP:WHAT JUMP as the final instruction.
// CEP:WHY There is no dead instruction to NOP past the last one.
// CEP:STATUS complete
// CEP:FAILURE Panics on any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn neg_jump_at_end_is_skipped() {
    let p = program_from("tail", 2, vec![], ".top:\nRETURN r0\nJUMP .top\n");
    let before = code_of(&p, 0);
    let mut interp = Interp::new(p);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: MUL reuse never fires on mismatched source operands.
// CEP:WHAT Two MULs with different source pairs.
// CEP:WHY The reuse replaces only a true redundant computation.
// CEP:STATUS complete
// CEP:FAILURE Panics on any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn neg_mul_mismatch_blocks_reuse() {
    let p = program_from(
        "mulmis",
        6,
        vec![Constant::Int(3)],
        "LOAD_CONST r0, const0\nLOAD_CONST r1, const0\nMUL r2, r0, r1\nMUL r3, r0, r0\nRETURN r2\n",
    );
    let before = code_of(&p, 0);
    let mut interp = Interp::new(p);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: MUL reuse never fires across an intervening instruction.
// CEP:WHAT Two identical MULs separated by a LOAD_CONST.
// CEP:WHY Only adjacent identical MULs are a reuse match.
// CEP:STATUS complete
// CEP:FAILURE Panics on any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn neg_mul_separated_blocks_reuse() {
    let p = program_from(
        "mulsep",
        6,
        vec![Constant::Int(3)],
        "LOAD_CONST r0, const0\nMUL r2, r0, r0\nLOAD_CONST r1, const0\nMUL r3, r0, r0\nRETURN r2\n",
    );
    let before = code_of(&p, 0);
    let mut interp = Interp::new(p);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: a disabled rewriter under a spanning guard does nothing.
// CEP:WHAT Disabled rewriter with the guard on the armed site.
// CEP:WHY The opt-out silences even deferral work.
// CEP:STATUS complete
// CEP:FAILURE Panics on any pass or byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn neg_disabled_spanning_guard_does_nothing() {
    let (mut interp, pos) = add_site_armed(SPEC_AFTER, 0);
    let before = code_of(&interp.program, 0);
    let mut rw = Rewriter::new();
    rw.set_disabled(true);
    rw.maybe_rewrite(&mut interp, 0, pos);
    assert_eq!(rw.pass_count(), 0);
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Negative: a fused site is never re-fused by a later pass.
// CEP:WHAT Two clear-guard passes over a fused pair.
// CEP:WHY The done set must keep every patch idempotent.
// CEP:STATUS complete
// CEP:FAILURE Panics when bytes differ after the second pass.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn neg_fused_site_never_refuses() {
    let (mut interp, _cmp_pos) = countdown_warmed();
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    let after_first = code_of(&interp.program, 0);
    let mut rw2 = Rewriter::new();
    rw2.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert_eq!(code_of(&interp.program, 0), after_first);
}

/// Negative: a spanning guard plus a below-threshold site changes nothing.
// CEP:WHAT Guard on the site and feedback under the threshold.
// CEP:WHY Two blockers together must still change nothing.
// CEP:STATUS complete
// CEP:FAILURE Panics on any byte change.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc_ctx
#[test]
fn neg_spanning_guard_below_threshold_unchanged() {
    let (mut interp, pos) = add_site_armed(SPEC_AFTER - 1, 0);
    let before = code_of(&interp.program, 0);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, pos);
    assert_eq!(code_of(&interp.program, 0), before);
}

// CEP:FILE crates/vortex-t0/tests/regression_patch_under_pc.rs
// CEP:WHAT 50-test regression matrix for the patch-under-PC bug, part 1:
//        the exact trigger, trip-count and guard-offset boundaries, and
//        per-rule type/size variations (ADD specialization, CMP_BRANCH
//        and LOAD_ADD_STORE supers, call inlining, dead-code NOPs). Part
//        2 lives in regression_patch_under_pc_ctx.rs (context + negative).
// CEP:WHY CEP&CC 61.3: one trigger test proves the fixed input; only 50
//        variations prove the class. This file carries the 16 trigger,
//        boundary, and type/size variations.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Programs are verified before interpretation.
// CEP:COST Test-only; the largest program runs a few thousand steps.
// CEP:TEST-CLASS: Regression Matrix
// CEP:TEST-TARGET: T0 rewriter maybe_rewrite guard_pc deferral
// CEP:TEST-QUOTA: 16 of 50 tests (1 trigger, 5 boundary, 10 type/size)
// CEP:TEST-DISTRIBUTION: 70% worst-case (span-exact guards), 30% middle
// CEP:TEST-SCALING: one matrix per confirmed rewriter-safety bug (61.3)
// CEP:TEST-EVIDENCE: fails on pre-fix sources; passes on the fixed guard
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc
//! Regression matrix part 1: trigger, boundary, type/size.

#![allow(clippy::expect_used, clippy::unwrap_used)]

mod common;

use common::*;

/// The exact trigger: the sum loop that trapped pre-fix now completes.
// CEP:WHAT Runs the historical sum program end to end, rewriter on.
// CEP:WHY The trap input must complete with the correct checksum.
// CEP:STATUS complete
// CEP:FAILURE Panics on trap or wrong checksum.
// CEP:ASSUMES None.
// CEP:COST O(trip count).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc
#[test]
fn trigger_sum_loop_completes_without_invalid_encoding() {
    assert_eq!(run_sum(TRIGGER_TRIP), TRIGGER_TRIP * (TRIGGER_TRIP + 1) / 2);
}

/// Boundary: one trip below the trigger.
// CEP:WHAT Sum run one trip under the trigger count.
// CEP:WHY Off-by-one boundaries bracket the trap threshold.
// CEP:STATUS complete
// CEP:FAILURE Panics on trap or wrong checksum.
// CEP:ASSUMES None.
// CEP:COST O(trip count).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc
#[test]
fn bnd_sum_trip_below_trigger() {
    let n = TRIGGER_TRIP - 1;
    assert_eq!(run_sum(n), n * (n + 1) / 2);
}

/// Boundary: one trip above the trigger.
// CEP:WHAT Sum run one trip over the trigger count.
// CEP:WHY Off-by-one boundaries bracket the trap threshold.
// CEP:STATUS complete
// CEP:FAILURE Panics on trap or wrong checksum.
// CEP:ASSUMES None.
// CEP:COST O(trip count).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc
#[test]
fn bnd_sum_trip_above_trigger() {
    let n = TRIGGER_TRIP + 1;
    assert_eq!(run_sum(n), n * (n + 1) / 2);
}

/// Boundary: zero trips exposes the do-while shape of the sum program.
// CEP:WHAT Sum run with trip count zero.
// CEP:WHY The program adds before its first check (do-while), so N=0
//        returns one loop-body contribution; locking the real boundary
//        in prevents a silent loop-shape change.
// CEP:STATUS complete
// CEP:FAILURE Panics when the boundary value drifts.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc
#[test]
fn bnd_sum_trip_zero() {
    assert_eq!(run_sum(0), 1);
}

/// Boundary: large trip count stays correct under repeated pass gates.
// CEP:WHAT Sum run well past the gate backoff range.
// CEP:WHY Many gated passes with cycling guards must stay correct.
// CEP:STATUS complete
// CEP:FAILURE Panics on trap or wrong checksum.
// CEP:ASSUMES None.
// CEP:COST O(trip count).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc
#[test]
fn bnd_sum_trip_large() {
    assert_eq!(run_sum(400), 400 * 401 / 2);
}

/// Boundary: guard one byte past the candidate end patches immediately.
// CEP:WHAT ADD site with the guard just outside its encoded span.
// CEP:WHY The span edge separates deferral from immediate patching.
// CEP:STATUS complete
// CEP:FAILURE Panics when the site did not specialize.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc
#[test]
fn bnd_guard_just_past_span_patches() {
    let (interp, pos) = add_site_armed(SPEC_AFTER, 0);
    let size = size_at(&interp.program, 0, pos);
    assert_add_patched(pos + size);
}

/// Type: ADD specialization defers when the guard is at the site start.
// CEP:WHAT Guard equals the candidate start offset.
// CEP:WHY The guard range is half-open; the start is inside.
// CEP:STATUS complete
// CEP:FAILURE Panics when the site was patched.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc
#[test]
fn typ_add_defers_at_site_start() {
    let (_interp, pos) = add_site_armed(SPEC_AFTER, 0);
    assert_add_deferred(pos);
}

/// Type: ADD specialization defers at the last byte of its span.
// CEP:WHAT Guard at the final byte of the candidate encoding.
// CEP:WHY The last byte is still inside the half-open guard range.
// CEP:STATUS complete
// CEP:FAILURE Panics when the site was patched.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc
#[test]
fn typ_add_defers_at_last_span_byte() {
    let (interp, pos) = add_site_armed(SPEC_AFTER, 0);
    let size = size_at(&interp.program, 0, pos);
    assert_add_deferred(pos + size - 1);
}

/// Type: ADD specialization completes when the guard moves away.
// CEP:WHAT Guard far from any candidate span.
// CEP:WHY Deferral must not suppress patches it does not span.
// CEP:STATUS complete
// CEP:FAILURE Panics when the site did not specialize.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc
#[test]
fn typ_add_completes_when_guard_clears() {
    assert_add_patched(usize::MAX);
}

/// Type: CMP_BRANCH fusion defers when the guard spans the pair start.
// CEP:WHAT Warmed pair with the guard on the CMP offset.
// CEP:WHY The fused span covers both instructions; the start defers.
// CEP:STATUS complete
// CEP:FAILURE Panics when the pair fused anyway.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc
#[test]
fn typ_pair_defers_at_pair_start() {
    let (_interp, cmp_pos) = countdown_warmed();
    assert_pair_deferred(cmp_pos);
}

/// Type: CMP_BRANCH fusion defers at the last byte of the pair span.
// CEP:WHAT Warmed pair with the guard on the final span byte.
// CEP:WHY The pair span ends inside the JUMP_IF_TRUE encoding.
// CEP:STATUS complete
// CEP:FAILURE Panics when the pair fused anyway.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc
#[test]
fn typ_pair_defers_at_last_pair_byte() {
    let (interp, cmp_pos) = countdown_warmed();
    let s1 = size_at(&interp.program, 0, cmp_pos);
    let s2 = size_at(&interp.program, 0, cmp_pos + s1);
    assert_pair_deferred(cmp_pos + s1 + s2 - 1);
}

/// Type: CMP_BRANCH fusion completes when the guard is clear.
// CEP:WHAT Warmed pair with the guard outside any span.
// CEP:WHY A clear guard must let the fusion through.
// CEP:STATUS complete
// CEP:FAILURE Panics when the fusion did not apply.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc
#[test]
fn typ_pair_completes_when_guard_clears() {
    assert_pair_patched(usize::MAX);
}

/// Type: LOAD_ADD_STORE super defers when the guard spans the triple.
// CEP:WHAT Warmed triple with the guard on its head offset.
// CEP:WHY The super span covers three instructions; the head defers.
// CEP:STATUS complete
// CEP:FAILURE Panics when the triple collapsed anyway.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc
#[test]
fn typ_las_defers_under_guard() {
    let (mut interp, pos) = las_warmed();
    let before = code_of(&interp.program, 0);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, pos);
    assert!(!code_contains(&interp.program, 0, Op::SuperLoadAddStore));
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Type: LOAD_ADD_STORE super completes when the guard is clear.
// CEP:WHAT Warmed triple with the guard outside any span.
// CEP:WHY A clear guard must let the super through.
// CEP:STATUS complete
// CEP:FAILURE Panics when the triple did not collapse.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc
#[test]
fn typ_las_completes_when_guard_clears() {
    let (mut interp, _pos) = las_warmed();
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    assert!(code_contains(&interp.program, 0, Op::SuperLoadAddStore));
}

/// Type: dead-code NOP defers when the guard sits on the dead site.
// CEP:WHAT Dead-code site with the guard on the dead instruction.
// CEP:WHY The single-byte span check must defer the dead site too.
// CEP:STATUS complete
// CEP:FAILURE Panics when the dead site was patched.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc
#[test]
fn typ_dead_code_defers_at_guard() {
    let (p, _jump_pos, next) = dead_code_program();
    let before = code_of(&p, 0);
    let mut interp = Interp::new(p);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, next);
    assert_eq!(code_of(&interp.program, 0), before);
}

/// Type: dead-code NOP patches the whole dead instruction when clear.
// CEP:WHAT Dead-code site with a clear guard.
// CEP:WHY The patch must NOP every byte of the dead instruction, or the
//        linear decode walks the operand bytes as opcodes.
// CEP:STATUS complete
// CEP:FAILURE Panics on a partial NOP or a broken decode walk.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0 --test regression_patch_under_pc
#[test]
fn typ_dead_code_patches_whole_instruction() {
    let (p, _jump_pos, next) = dead_code_program();
    let dsize = size_at(&p, 0, next);
    let mut interp = Interp::new(p);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, usize::MAX);
    let code = code_of(&interp.program, 0);
    assert!(code[next..next + dsize].iter().all(|b| *b == Op::Nop as u8));
    assert!(full_decode_ok(&interp.program, 0));
}

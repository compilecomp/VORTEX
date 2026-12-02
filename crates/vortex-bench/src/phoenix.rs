// CEP:FILE crates/vortex-bench/src/phoenix.rs
// CEP:WHAT PHOENIX bench: one complete migrate and publish cycle, swap
//        request, migration plan, publication, and a safepoint pass that
//        migrates registered frames across the new code boundary.
// CEP:WHY The swap cycle is the on-stack replacement fast path; its
//        single-cycle cost is the deoptimization tier's headline number.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A refused swap or publish panics and the harness records
//        a skip row; safepoint outcome counts pin real migration work.
// CEP:ASSUMES The swap fixtures mirror the invariant tests: two old
//        safepoint anchors mapping to one resumable and one bare new
//        anchor.
// CEP:COST O(frames) per cycle.
// CEP:EVIDENCE cargo run -q -p vortex-bench

//! PHOENIX bench module.

use crate::{measure, Row};
use vortex_ir::{Effect, Type};
use vortex_phoenix::anchor::{AnchorDiff, AnchorRole, FrameExpectation, NewAnchor, OldAnchor};
use vortex_phoenix::dispatch::{StaticFacts, VersionConstraint};
use vortex_phoenix::frame::{FrameState, LiveVar, StateToken};
use vortex_phoenix::migrate::{AdoptionModel, FrameOutcome};
use vortex_phoenix::pipeline::{PhoenixRuntime, SwapRequest};
use vortex_tier::Tier;
use vortex_ugb::Program;

/// Frames registered and migrated per cycle.
const FRAME_COUNT: usize = 8;

/// Builds one live variable fixture.
// CEP:WHAT Wraps LiveVar construction.
// CEP:WHY Expectations list the live state a resume stub must adopt.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -q -p vortex-bench
fn var(slot: u32, name: &str) -> LiveVar {
    LiveVar {
        slot,
        name: name.to_string(),
        ty: Type::Int64,
    }
}

/// Builds one state token fixture.
// CEP:WHAT Wraps StateToken construction.
// CEP:WHY Frames carry the effect state they were compiled under.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -q -p vortex-bench
fn tok(region_class: u32) -> StateToken {
    StateToken {
        region_class,
        effect: Effect::MemRead,
    }
}

/// Builds a frame state with live variables and tokens.
// CEP:WHAT Wraps FrameState construction.
// CEP:WHY Safepoint frames need live state for the migration map.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -q -p vortex-bench
fn frame_xy(function: u32, version: u32, anchor: u32) -> FrameState {
    FrameState::bare(0, function, version, anchor)
        .with_live(vec![var(8, "x"), var(9, "y")])
        .with_tokens(vec![tok(1)])
}

/// Builds the new-anchor expectation for certified re-entry.
// CEP:WHAT Wraps FrameExpectation construction.
// CEP:WHY The resumable new anchor must know what state it adopts.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -q -p vortex-bench
fn expect_xy() -> FrameExpectation {
    FrameExpectation::new(vec![var(0, "x"), var(1, "y")], vec![tok(1)])
}

/// Builds the swap request fixture.
// CEP:WHAT Wraps SwapRequest construction with the anchor map.
// CEP:WHY Old safepoint anchors 10 and 11 map to new anchors 20 and 21,
//        mirroring the invariant test fixtures exactly.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -q -p vortex-bench
fn swap_request() -> SwapRequest {
    SwapRequest {
        function: 1,
        new_version: 2,
        new_unit: Program::default(),
        diff: AnchorDiff::from_pairs(vec![(10, vec![20]), (11, vec![21])]),
        old_anchors: vec![
            OldAnchor::new(10, AnchorRole::Safepoint),
            OldAnchor::new(11, AnchorRole::Safepoint),
        ],
        new_anchors: vec![
            NewAnchor::resumable(20, Tier::T1, expect_xy()),
            NewAnchor::bare(21),
        ],
        constraint: VersionConstraint::default(),
        facts: StaticFacts::default(),
        adoption: AdoptionModel::OptimizedReEntry,
        chained: false,
    }
}

/// Runs the PHOENIX bench and appends its row.
// CEP:WHAT Measures one migrate and publish cycle per workload run.
// CEP:WHY The checksum accumulates certified re-entries plus deferrals
//        from the safepoint pass over the registered frames.
// CEP:STATUS complete
// CEP:FAILURE Zero re-entries and deferrals collapse the checksum.
// CEP:ASSUMES Frames of region 0 route through the swap map.
// CEP:COST O(samples x iters x frames).
// CEP:EVIDENCE cargo run -q -p vortex-bench
// CEP:ID: BENCH-a10
pub fn run(rows: &mut Vec<Row>) {
    let row = measure(
        "phoenix/migrate_publish",
        "request_swap, publish, and one safepoint pass over 8 frames",
        3,
        15,
        4,
        move || {
            let mut runtime = PhoenixRuntime::new();
            runtime.install(1, 1);
            let frames: Vec<FrameState> = (0..FRAME_COUNT)
                .map(|i| frame_xy(1, 1, 10 + u32::try_from(i).unwrap_or(0) % 2))
                .collect();
            runtime.register_frames(0, frames);
            let plan = runtime.request_swap(swap_request()).expect("swap");
            let receipt = runtime.publish(plan).expect("publish");
            let migrating: Vec<FrameState> = (0..FRAME_COUNT)
                .map(|i| frame_xy(1, 1, 10 + u32::try_from(i).unwrap_or(0) % 2))
                .collect();
            let report = runtime.at_safepoint(0, migrating);
            let mut acc = receipt.epoch;
            for (_, outcome) in &report.outcomes {
                match outcome {
                    FrameOutcome::ReEnter { .. } => acc = acc.wrapping_add(2),
                    FrameOutcome::Deferred => acc = acc.wrapping_add(3),
                    FrameOutcome::NaturalExit { .. } => acc = acc.wrapping_add(5),
                    FrameOutcome::MaterializeT0 { .. } => acc = acc.wrapping_add(7),
                    FrameOutcome::Untouched => acc = acc.wrapping_add(1),
                }
            }
            acc.wrapping_add(runtime.residency_of(1, 1))
        },
    );
    rows.push(row);
}

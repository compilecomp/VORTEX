// CEP:FILE crates/vortex-phoenix/src/migrate.rs
// CEP:WHAT Per-thread migration at cooperative safepoints: the adoption
//        model, per-frame outcomes, recorded refusals, and the total
//        migration walk (design 6.5, 6.6).
// CEP:WHY Migration happens per thread at explicit safepoint events;
//        every frame gets a defined outcome and no refusal is silent.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE The walk is total; every frame receives an outcome.
// CEP:ASSUMES The lookup resolves the active swap state per function.
// CEP:COST O(frames * decision cost).
// CEP:EVIDENCE cargo test -p vortex-phoenix
//! Per-thread migration at cooperative safepoints (design 6.5, 6.6).

use crate::anchor::{FrameDecision, MigrationMap, T0Reason};
use crate::dispatch::VersionConstraint;
use crate::frame::FrameState;

/// The adoption model for one swap (design 6.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdoptionModel {
    /// Natural-exit versioned dispatch: the default model with Erlang
    /// OTP semantics; existing frames run their current call in old code.
    NaturalExit,
    /// Certificate-gated optimized re-entry: opt-in per function.
    OptimizedReEntry,
}

/// Why migration refused or deferred one frame. Refusals are recorded,
/// not silent (invariant 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusalReason {
    /// The frame holds monitors and defers inside its effect barrier.
    Barrier,
    /// The guest predicate failed for this frame at migration time.
    PredicateFailed,
}

/// One recorded refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameRefusal {
    /// The refused frame.
    pub frame_id: u64,
    /// The frame's function.
    pub function: u32,
    /// The frame's anchor.
    pub anchor: u32,
    /// The refusal reason.
    pub reason: RefusalReason,
}

/// Per-frame outcome at a safepoint (design 6.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameOutcome {
    /// The frame belongs to another region: untouched (invariant 6).
    Untouched,
    /// The frame continues in old code to natural exit.
    NaturalExit {
        /// The recorded refusal, when the exit was a refusal.
        refusal: Option<RefusalReason>,
    },
    /// The frame defers inside its effect barrier (invariants 3 and 5).
    Deferred,
    /// The frame re-enters new code at the certified stub.
    ReEnter {
        /// The resume stub serving the re-entry.
        stub_id: u32,
        /// The new anchor to resume at.
        new_anchor: u32,
    },
    /// The frame materializes to T0 at its source state.
    MaterializeT0 {
        /// Why the fast path was refused.
        reason: T0Reason,
    },
}

/// The report of one safepoint migration over one thread's frames.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MigrationReport {
    /// One outcome per frame, keyed by frame id.
    pub outcomes: Vec<(u64, FrameOutcome)>,
    /// The recorded refusals (barrier deferrals and predicate failures).
    pub refusals: Vec<FrameRefusal>,
}

impl MigrationReport {
    /// The outcome recorded for one frame.
    // CEP:WHAT Looks up one frame's outcome.
    // CEP:WHY Tests and tooling read outcomes per frame.
    // CEP:STATUS complete
    // CEP:FAILURE None for unknown frame ids.
    // CEP:ASSUMES None.
    // CEP:COST O(|outcomes|).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn outcome_of(&self, frame_id: u64) -> Option<&FrameOutcome> {
        self.outcomes
            .iter()
            .find(|(id, _)| *id == frame_id)
            .map(|(_, outcome)| outcome)
    }

    /// How many frames actually migrated (re-entry or T0).
    // CEP:WHAT Counts migrated frames.
    // CEP:WHY Cost accounting distinguishes migration from deferral.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(|outcomes|).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn migrated(&self) -> usize {
        self.outcomes
            .iter()
            .filter(|(_, o)| {
                matches!(
                    o,
                    FrameOutcome::ReEnter { .. } | FrameOutcome::MaterializeT0 { .. }
                )
            })
            .count()
    }
}

/// Migrates one thread's frames at a cooperative safepoint. The lookup
/// resolves the active swap state per function; None means the frame is
/// untouched by any swap (region locality, invariant 6). Barrier frames
/// defer; predicate failures refuse with a recorded refusal; the rest
/// follow the adoption model (design 6.5 steps 1-3 and 6.6).
// CEP:WHAT Runs the per-frame migration walk for one thread.
// CEP:WHY Per-thread migration at safepoints is the bounded-pause model;
//        no global stop-the-world walk exists in this design.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; every frame gets a defined outcome.
// CEP:ASSUMES The map's decisions are total (invariant 1).
// CEP:COST O(frames * (|candidates| * (|live| + |tokens|))).
// CEP:ID: PHOENIX-a05
// CEP:EVIDENCE cargo test -p vortex-phoenix
pub fn migrate_frames<'m, F>(frames: &[FrameState], mut lookup: F) -> MigrationReport
where
    F: FnMut(u32) -> Option<(&'m MigrationMap, AdoptionModel, Option<VersionConstraint>)>,
{
    let mut report = MigrationReport::default();
    for frame in frames {
        let Some((map, adoption, constraint)) = lookup(frame.function) else {
            report
                .outcomes
                .push((frame.frame_id, FrameOutcome::Untouched));
            continue;
        };
        if frame.in_barrier() {
            report
                .outcomes
                .push((frame.frame_id, FrameOutcome::Deferred));
            report.refusals.push(FrameRefusal {
                frame_id: frame.frame_id,
                function: frame.function,
                anchor: frame.anchor,
                reason: RefusalReason::Barrier,
            });
            continue;
        }
        if let Some(predicate) = constraint.and_then(|c| c.predicate) {
            if !predicate.evaluate(frame) {
                report.outcomes.push((
                    frame.frame_id,
                    FrameOutcome::NaturalExit {
                        refusal: Some(RefusalReason::PredicateFailed),
                    },
                ));
                report.refusals.push(FrameRefusal {
                    frame_id: frame.frame_id,
                    function: frame.function,
                    anchor: frame.anchor,
                    reason: RefusalReason::PredicateFailed,
                });
                continue;
            }
        }
        match adoption {
            AdoptionModel::NaturalExit => {
                report
                    .outcomes
                    .push((frame.frame_id, FrameOutcome::NaturalExit { refusal: None }));
            }
            AdoptionModel::OptimizedReEntry => match map.decide(frame) {
                FrameDecision::Certified {
                    stub_id,
                    new_anchor,
                } => {
                    report.outcomes.push((
                        frame.frame_id,
                        FrameOutcome::ReEnter {
                            stub_id,
                            new_anchor,
                        },
                    ));
                }
                FrameDecision::MaterializeT0 { reason } => {
                    report
                        .outcomes
                        .push((frame.frame_id, FrameOutcome::MaterializeT0 { reason }));
                }
            },
        }
    }
    report
}

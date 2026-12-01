// CEP:FILE crates/vortex-phoenix/src/stub.rs
// CEP:WHAT Resume stubs as structured data: the state-transfer plan that
//        installs a materialized frame into the new code's tier layout,
//        plus the migration-time certificate re-check.
// CEP:WHY Phoenix owns the stub shape for all tiers (design 6.5); v1
//        models stubs as plain data so the decision logic is testable
//        without machine code, and tier compilers emit instances later.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Construction returns typed StubError values; re-entry
//        validation returns typed T0Reason values; neither panics.
// CEP:ASSUMES The plan transfers by source-variable name; slot ids of old
//        and new code may differ (the certificate binds names, not ids).
// CEP:COST O(|plan|) per emission; O(|plan| + |live|) per re-entry check.
// CEP:EVIDENCE cargo test -p vortex-phoenix
//! Resume stubs as structured data (Phoenix design 6.5).

use vortex_ir::{DeoptValue, Type};
use vortex_tier::Tier;

use crate::anchor::{FrameExpectation, NewAnchor, T0Reason};
use crate::frame::{live_set_equal, tokens_compatible, FrameState, LiveVar};

/// One state-transfer step of a resume stub: the materialized value of
/// the named source variable installs into the target slot of the new
/// tier's frame layout.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SlotTransfer {
    /// The source-level variable name in the materialized state.
    pub source_var: String,
    /// The target slot in the new tier's frame layout.
    pub target_slot: u32,
}

/// Errors that refuse stub emission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StubError {
    /// The plan does not cover every expected live variable.
    SlotPlanIncomplete {
        /// The first uncovered variable name.
        missing: String,
    },
    /// Two transfers write the same target slot.
    DuplicateTarget {
        /// The contested target slot.
        target: u32,
    },
    /// The anchor does not support a single-frame continuation (design
    /// 6.5 inline-boundary scope); no stub can be emitted for it in v1.
    AnchorNotResumable {
        /// The refused anchor id.
        anchor: u32,
    },
}

impl std::fmt::Display for StubError {
    // CEP:WHAT Renders a stub error.
    // CEP:WHY Diagnostics must name the refused anchor or slot.
    // CEP:STATUS complete
    // CEP:FAILURE Formatter errors only.
    // CEP:ASSUMES None.
    // CEP:COST O(fields).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StubError::SlotPlanIncomplete { missing } => {
                write!(f, "slot plan does not cover variable {missing}")
            }
            StubError::DuplicateTarget { target } => {
                write!(f, "slot plan writes target slot {target} twice")
            }
            StubError::AnchorNotResumable { anchor } => {
                write!(f, "anchor {anchor} needs a multi-frame continuation")
            }
        }
    }
}

impl std::error::Error for StubError {}

/// A resume stub: one per certified anchor per tier, emitted by the new
/// code's own compiler in migration-respecting mode and owned by Phoenix.
#[derive(Debug, Clone, PartialEq)]
pub struct ResumeStub {
    /// Model id of the stub.
    pub stub_id: u32,
    /// The new-code anchor the stub resumes at.
    pub new_anchor: u32,
    /// The tier whose frame layout the plan targets.
    pub tier: Tier,
    /// The state the stub expects at entry.
    pub expected: FrameExpectation,
    /// The ordered state-transfer plan.
    pub slot_plan: Vec<SlotTransfer>,
}

impl ResumeStub {
    /// Re-checks the certificate against the actual materialized frame
    /// at the migration safepoint (design 6.4: certificates gate the
    /// fast path per frame, not only at map construction).
    // CEP:WHAT Validates a frame against the stub's expected state.
    // CEP:WHY Map-time certificates use compile-time expectations; the
    //        frame arriving at the safepoint is the migration-time truth.
    // CEP:STATUS complete
    // CEP:FAILURE Returns the failing certificate half, never panics.
    // CEP:ASSUMES The frame's live list is sorted.
    // CEP:COST O(|live|) for the set comparison plus O(|live|^2) for the
    //        name lookups.
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn matches_frame(&self, frame: &FrameState) -> Result<(), T0Reason> {
        if !live_set_equal(&frame.live, &self.expected.live) {
            return Err(T0Reason::CertificateFailed {
                live_set: false,
                tokens: true,
            });
        }
        if !tokens_compatible(&frame.tokens, &self.expected.tokens) {
            return Err(T0Reason::CertificateFailed {
                live_set: true,
                tokens: false,
            });
        }
        Ok(())
    }

    /// Resolves the mapped state: the value of every planned source
    /// variable taken from the frame's deopt payload, keyed by target
    /// slot. This is the state the stub installs on re-entry.
    // CEP:WHAT Produces the mapped (target slot, value) list.
    // CEP:WHY Re-entry consumes concrete values, not plans.
    // CEP:STATUS complete
    // CEP:FAILURE A missing source variable is a LiveSetMismatch refusal.
    // CEP:ASSUMES The frame passed matches_frame first.
    // CEP:COST O(|plan| * |live|).
    // CEP:ID: PHOENIX-a01
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn plan_transfers(&self, frame: &FrameState) -> Result<Vec<(u32, DeoptValue)>, T0Reason> {
        let mut mapped = Vec::with_capacity(self.slot_plan.len());
        for step in &self.slot_plan {
            let var = frame.live.iter().find(|v| v.name == step.source_var);
            let Some(var) = var else {
                return Err(T0Reason::CertificateFailed {
                    live_set: false,
                    tokens: true,
                });
            };
            let Some(value) = frame.values.slot(var.slot) else {
                return Err(T0Reason::CertificateFailed {
                    live_set: false,
                    tokens: true,
                });
            };
            mapped.push((step.target_slot, value.clone()));
        }
        Ok(mapped)
    }
}

/// Emits the stub for one migration-respecting new anchor: the plan
/// transfers each expected live variable into target slots in live-set
/// order. Refuses anchors without a derivable expectation or without a
/// single-frame continuation.
// CEP:WHAT Builds and validates the structured stub for one anchor.
// CEP:WHY Stub emission is Phoenix-owned machinery behind the
//        certificate gate; the structured shape is the v1 contract.
// CEP:STATUS complete
// CEP:FAILURE StubError for plans that miss variables, duplicate target
//        slots, or anchors that need multi-frame continuations.
// CEP:ASSUMES The anchor's expectation carries the live set in slot order.
// CEP:COST O(|live|).
// CEP:ID: PHOENIX-a02
// CEP:EVIDENCE cargo test -p vortex-phoenix
pub fn emit_stub(stub_id: u32, anchor: &NewAnchor) -> Result<ResumeStub, StubError> {
    let Some(expected) = anchor.expectation.clone() else {
        return Err(StubError::AnchorNotResumable { anchor: anchor.id });
    };
    if !expected.single_frame {
        return Err(StubError::AnchorNotResumable { anchor: anchor.id });
    }
    let mut slot_plan = Vec::with_capacity(expected.live.len());
    for (target_slot, var) in expected.live.iter().enumerate() {
        slot_plan.push(SlotTransfer {
            source_var: var.name.clone(),
            target_slot: target_slot as u32,
        });
    }
    let stub = ResumeStub {
        stub_id,
        new_anchor: anchor.id,
        tier: anchor.tier,
        expected,
        slot_plan,
    };
    validate_stub(&stub)?;
    Ok(stub)
}

/// Checks plan coverage and target uniqueness for one stub.
// CEP:WHAT Validates a stub's slot plan.
// CEP:WHY A partial plan would silently drop live state.
// CEP:STATUS complete
// CEP:FAILURE StubError naming the first uncovered variable or the first
//        duplicated target slot.
// CEP:ASSUMES The stub's expectation lists every required variable.
// CEP:COST O(|plan|).
// CEP:EVIDENCE cargo test -p vortex-phoenix
fn validate_stub(stub: &ResumeStub) -> Result<(), StubError> {
    let mut seen_targets: Vec<u32> = Vec::new();
    for var in &stub.expected.live {
        let covered = stub.slot_plan.iter().any(|s| s.source_var == var.name);
        if !covered {
            return Err(StubError::SlotPlanIncomplete {
                missing: var.name.clone(),
            });
        }
    }
    for step in &stub.slot_plan {
        if seen_targets.contains(&step.target_slot) {
            return Err(StubError::DuplicateTarget {
                target: step.target_slot,
            });
        }
        seen_targets.push(step.target_slot);
    }
    Ok(())
}

/// The live variable a test or caller builds for expectations.
// CEP:WHAT Convenience constructor for a named integer variable.
// CEP:WHY Expectations are written everywhere; one constructor keeps
//        call sites short.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-phoenix
pub fn int_var(slot: u32, name: &str) -> LiveVar {
    LiveVar {
        slot,
        name: name.to_string(),
        ty: Type::Int64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::StateToken;
    use vortex_ir::Effect;
    use vortex_tier::Tier;

    /// Emission refuses anchors without expectations or with multi-frame
    /// continuations, and rejects plans that drop variables.
    // CEP:WHAT Tests stub emission refusals.
    // CEP:WHY Negative behavior of PHOENIX-a01 must be observable.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    #[test]
    fn emission_refusals() {
        let bare = NewAnchor::bare(5);
        assert_eq!(
            emit_stub(0, &bare),
            Err(StubError::AnchorNotResumable { anchor: 5 })
        );
        let multi = NewAnchor::resumable(
            6,
            Tier::T1,
            FrameExpectation::multi(vec![int_var(0, "a")], vec![]),
        );
        assert_eq!(
            emit_stub(1, &multi),
            Err(StubError::AnchorNotResumable { anchor: 6 })
        );
        let full = NewAnchor::resumable(
            7,
            Tier::T1,
            FrameExpectation::new(vec![int_var(0, "a"), int_var(1, "b")], vec![]),
        );
        let mut stub = emit_stub(2, &full).unwrap();
        stub.slot_plan.clear();
        assert_eq!(
            validate_stub(&stub),
            Err(StubError::SlotPlanIncomplete {
                missing: "a".into()
            })
        );
    }

    /// plan_transfers resolves values by variable name.
    // CEP:WHAT Tests mapped-state resolution.
    // CEP:WHY Re-entry needs concrete values keyed by target slot.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    #[test]
    fn plan_resolves_values() {
        let anchor = NewAnchor::resumable(
            3,
            Tier::T1,
            FrameExpectation::new(vec![int_var(0, "x")], vec![]),
        );
        let stub = emit_stub(4, &anchor).unwrap();
        let frame = FrameState::bare(0, 1, 1, 10)
            .with_live(vec![int_var(8, "x")])
            .with_values(vortex_ir::DeoptMeta::new(vec![(8, DeoptValue::Int(41))]));
        let mapped = stub.plan_transfers(&frame).unwrap();
        assert_eq!(mapped, vec![(0, DeoptValue::Int(41))]);
    }

    /// matches_frame rejects live-set and token mismatches.
    // CEP:WHAT Tests the migration-time certificate re-check.
    // CEP:WHY Certificate mismatch refuses re-entry (core scenario).
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    #[test]
    fn matches_frame_rejects_mismatch() {
        let anchor = NewAnchor::resumable(
            3,
            Tier::T1,
            FrameExpectation::new(
                vec![int_var(0, "x")],
                vec![StateToken {
                    region_class: 1,
                    effect: Effect::MemRead,
                }],
            ),
        );
        let stub = emit_stub(4, &anchor).unwrap();
        let good = FrameState::bare(0, 1, 1, 10)
            .with_live(vec![int_var(8, "x")])
            .with_tokens(vec![StateToken {
                region_class: 1,
                effect: Effect::MemRead,
            }]);
        assert!(stub.matches_frame(&good).is_ok());
        let bad_live = FrameState::bare(1, 1, 1, 10).with_live(vec![int_var(8, "y")]);
        assert!(stub.matches_frame(&bad_live).is_err());
        let bad_tokens = FrameState::bare(2, 1, 1, 10)
            .with_live(vec![int_var(8, "x")])
            .with_tokens(vec![StateToken {
                region_class: 2,
                effect: Effect::MemRead,
            }]);
        assert!(stub.matches_frame(&bad_tokens).is_err());
    }
}

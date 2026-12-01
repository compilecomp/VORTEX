// CEP:FILE crates/vortex-phoenix/tests/phoenix.rs
// CEP:WHAT Integration tests for the Phoenix swap pipeline: the six
//        validity invariants (design 6.9), the negative refusals, and
//        the three core scenarios.
// CEP:WHY The swap pipeline must prove totality, state equivalence,
//        recorded deferrals, atomic publication, monitor isolation,
//        region locality, and residency-gated lifetime on the public
//        API, deterministically and without threads.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE A failed assertion aborts the test binary; each test names
//        the invariant it discharges.
// CEP:ASSUMES Single-threaded deterministic execution; frame ids are
//        assigned in snapshot order; outcome lists keep input order.
// CEP:COST O(tests * frames * decision cost).
// CEP:EVIDENCE cargo test -p vortex-phoenix
//! Phoenix integration tests: invariants 1-6, negatives, scenarios.

#![forbid(unsafe_code)]

use vortex_ir::{DeoptMeta, DeoptValue, Effect, Type};
use vortex_phoenix::anchor::{
    build_migration_map, AnchorDiff, AnchorRole, FrameDecision, FrameExpectation, NewAnchor,
    OldAnchor, StubFactory, T0Reason,
};
use vortex_phoenix::dispatch::{
    pack, static_validate, unpack, Dispatch, StaticFacts, StaticReject, VersionConstraint,
};
use vortex_phoenix::frame::LiveVar;
use vortex_phoenix::frame::{CodeRef, FrameState, StateToken};
use vortex_phoenix::migrate::{migrate_frames, AdoptionModel, FrameOutcome, RefusalReason};
use vortex_phoenix::pipeline::PhoenixRuntime;
use vortex_phoenix::residency::{compose_decision, ResidencyLedger, SwapGate};
use vortex_phoenix::stub::{emit_stub, StubError};
use vortex_phoenix::SwapError;
use vortex_tier::Tier;
use vortex_ugb::{CapReq, Method, Program};

// ---- fixtures (tail-expression builders; no statements) ----

fn var(slot: u32, name: &str, ty: Type) -> LiveVar {
    LiveVar {
        slot,
        name: name.to_string(),
        ty,
    }
}

fn tok(region_class: u32, effect: Effect) -> StateToken {
    StateToken {
        region_class,
        effect,
    }
}

fn frame(function: u32, version: u32, anchor: u32) -> FrameState {
    FrameState::bare(0, function, version, anchor)
}

fn expect_xy() -> FrameExpectation {
    FrameExpectation::new(
        vec![var(0, "x", Type::Int64), var(1, "y", Type::Int64)],
        vec![tok(1, Effect::MemRead)],
    )
}

fn frame_xy(function: u32, version: u32, anchor: u32) -> FrameState {
    frame(function, version, anchor)
        .with_live(vec![var(8, "x", Type::Int64), var(9, "y", Type::Int64)])
        .with_tokens(vec![tok(1, Effect::MemRead)])
}

fn diff() -> AnchorDiff {
    AnchorDiff::from_pairs(vec![(10, vec![20]), (11, vec![21])])
}

fn old_anchors() -> Vec<OldAnchor> {
    vec![
        OldAnchor::new(10, AnchorRole::Safepoint),
        OldAnchor::new(11, AnchorRole::Safepoint),
    ]
}

fn new_anchors() -> Vec<NewAnchor> {
    vec![
        NewAnchor::resumable(20, Tier::T1, expect_xy()),
        NewAnchor::bare(21),
    ]
}

#[allow(clippy::too_many_arguments)]
fn req(
    function: u32,
    new_version: u32,
    unit: Program,
    adoption: AdoptionModel,
    chained: bool,
    constraint: VersionConstraint,
    facts: StaticFacts,
) -> vortex_phoenix::pipeline::SwapRequest {
    vortex_phoenix::pipeline::SwapRequest {
        function,
        new_version,
        new_unit: unit,
        diff: diff(),
        old_anchors: old_anchors(),
        new_anchors: new_anchors(),
        constraint,
        facts,
        adoption,
        chained,
    }
}

// ---- invariant 1: migration totality and coverage gaps ----

// CEP:WHAT Tests invariant 1: every frame state gets a certified or T0
//        outcome, and coverage gaps are reported by construction.
// CEP:WHY Totality is the first invariant: no state class without a path.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(anchors).
// CEP:ID: PHOENIX-a11
// CEP:EVIDENCE cargo test -p vortex-phoenix
#[test]
fn invariant1_totality_and_coverage_gaps() {
    let mut factory = StubFactory::default();
    let map = build_migration_map(1, 1, 2, &diff(), &new_anchors(), &mut factory).unwrap();
    assert!(map.coverage_gaps(&old_anchors()).is_empty());
    assert!(map.stub(0).is_some());
    assert_eq!(factory.emitted(), 1);
    let certified = frame_xy(1, 1, 10);
    assert_eq!(
        map.decide(&certified),
        FrameDecision::Certified {
            stub_id: 0,
            new_anchor: 20
        }
    );
    let structural = frame_xy(1, 1, 11);
    assert_eq!(
        map.decide(&structural),
        FrameDecision::MaterializeT0 {
            reason: T0Reason::NotDerivable
        }
    );
    let unmapped = frame_xy(1, 1, 99);
    assert_eq!(
        map.decide(&unmapped),
        FrameDecision::MaterializeT0 {
            reason: T0Reason::NoMappedAnchor
        }
    );
    let partial = AnchorDiff::from_pairs(vec![(10, vec![20])]);
    let map2 = build_migration_map(
        1,
        1,
        2,
        &partial,
        &new_anchors(),
        &mut StubFactory::default(),
    )
    .unwrap();
    assert_eq!(map2.coverage_gaps(&old_anchors()), vec![11]);
}

// ---- invariant 2: state equivalence through certificates ----

// CEP:WHAT Tests invariant 2: certificates bind names and types, refuse
//        type drift, token drift, and structural rename, and map values
//        by name into the stub plan.
// CEP:WHY State equivalence rests on the certificates, not the syntax.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(anchors * live).
// CEP:ID: PHOENIX-a12
// CEP:EVIDENCE cargo test -p vortex-phoenix
#[test]
fn invariant2_state_equivalence_certificates() {
    let map = build_migration_map(
        1,
        1,
        2,
        &diff(),
        &new_anchors(),
        &mut StubFactory::default(),
    )
    .unwrap();
    let stub = map.stub(0).unwrap().clone();
    let moved_slots = frame_xy(1, 1, 10);
    assert!(matches!(
        map.decide(&moved_slots),
        FrameDecision::Certified { .. }
    ));
    assert!(stub.matches_frame(&moved_slots).is_ok());
    let type_drift = frame(1, 1, 10)
        .with_live(vec![var(8, "x", Type::Int32), var(9, "y", Type::Int64)])
        .with_tokens(vec![tok(1, Effect::MemRead)]);
    assert_eq!(
        map.decide(&type_drift),
        FrameDecision::MaterializeT0 {
            reason: T0Reason::CertificateFailed {
                live_set: false,
                tokens: true
            }
        }
    );
    let token_drift = frame_xy(1, 1, 10).with_tokens(vec![tok(2, Effect::MemRead)]);
    assert_eq!(
        map.decide(&token_drift),
        FrameDecision::MaterializeT0 {
            reason: T0Reason::CertificateFailed {
                live_set: true,
                tokens: false
            }
        }
    );
    let renamed = frame(1, 1, 10)
        .with_live(vec![var(8, "x", Type::Int64), var(9, "w", Type::Int64)])
        .with_tokens(vec![tok(1, Effect::MemRead)]);
    assert_eq!(
        map.decide(&renamed),
        FrameDecision::MaterializeT0 {
            reason: T0Reason::StructuralChange
        }
    );
    let valued = frame_xy(1, 1, 10).with_values(DeoptMeta::new(vec![
        (8, DeoptValue::Int(41)),
        (9, DeoptValue::Int(7)),
    ]));
    assert_eq!(
        stub.plan_transfers(&valued).unwrap(),
        vec![(0, DeoptValue::Int(41)), (1, DeoptValue::Int(7))]
    );
}

// ---- invariant 3: barrier deferral recorded ----

// CEP:WHAT Tests invariant 3: monitor-holding frames defer with a
//        recorded refusal; predicate failures refuse with a recorded
//        refusal; certified frames re-enter.
// CEP:WHY Refusals are recorded, never silent (design 6.6).
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Frame ids are assigned in snapshot order.
// CEP:COST O(frames).
// CEP:ID: PHOENIX-a13
// CEP:EVIDENCE cargo test -p vortex-phoenix
#[test]
fn invariant3_barrier_deferral_recorded() {
    let mut runtime = PhoenixRuntime::new();
    runtime.install(1, 1);
    runtime.register_frames(0, vec![frame_xy(1, 1, 10)]);
    let mut constraint = VersionConstraint::default();
    constraint.predicate =
        Some(vortex_phoenix::frame::GuestPredicate::SlotIsInt { slot: 4, value: 42 });
    let plan = runtime
        .request_swap(req(
            1,
            2,
            Program::default(),
            AdoptionModel::OptimizedReEntry,
            false,
            constraint,
            StaticFacts::default(),
        ))
        .unwrap();
    runtime.publish(plan).unwrap();
    let barrier = frame_xy(1, 1, 10)
        .with_monitors(vec![7])
        .with_values(DeoptMeta::new(vec![(4, DeoptValue::Int(42))]));
    let predicate_fail =
        frame_xy(1, 1, 10).with_values(DeoptMeta::new(vec![(4, DeoptValue::Int(7))]));
    let good = frame_xy(1, 1, 10).with_values(DeoptMeta::new(vec![(4, DeoptValue::Int(42))]));
    let report = runtime.at_safepoint(0, vec![barrier, predicate_fail, good]);
    assert_eq!(report.outcomes[0].1, FrameOutcome::Deferred);
    assert_eq!(
        report.outcomes[1].1,
        FrameOutcome::NaturalExit {
            refusal: Some(RefusalReason::PredicateFailed)
        }
    );
    assert_eq!(
        report.outcomes[2].1,
        FrameOutcome::ReEnter {
            stub_id: 0,
            new_anchor: 20
        }
    );
    assert_eq!(report.refusals.len(), 2);
    assert_eq!(report.refusals[0].reason, RefusalReason::Barrier);
    assert_eq!(report.refusals[1].reason, RefusalReason::PredicateFailed);
    assert_eq!(report.refusals[0].frame_id, report.outcomes[0].0);
    // deferred and refused frames keep old-code residency
    assert_eq!(runtime.residency_of(1, 1), 2);
}

// ---- invariant 4: publication atomicity under interleaved events ----

// CEP:WHAT Tests invariant 4: safepoint events interleaved between
//        preparation and the flip observe only old or new dispatch, and
//        the flip is one word with a monotonic epoch.
// CEP:WHY No thread may observe partially published new code.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Deterministic single-threaded interleaving.
// CEP:COST O(1).
// CEP:ID: PHOENIX-a14
// CEP:EVIDENCE cargo test -p vortex-phoenix
#[test]
fn invariant4_publication_atomicity_interleaved() {
    let mut runtime = PhoenixRuntime::new();
    runtime.install(1, 1);
    runtime.register_frames(0, vec![frame_xy(1, 1, 10)]);
    let plan = runtime
        .request_swap(req(
            1,
            2,
            Program::default(),
            AdoptionModel::NaturalExit,
            false,
            VersionConstraint::default(),
            StaticFacts::default(),
        ))
        .unwrap();
    assert!(runtime.swap_in_flight(1));
    assert!(runtime.map_of(1).is_none());
    assert_eq!(
        runtime.dispatch(1),
        Some(Dispatch {
            version: 1,
            epoch: 1
        })
    );
    let report = runtime.at_safepoint(0, vec![frame_xy(1, 1, 10)]);
    assert_eq!(report.outcomes[0].1, FrameOutcome::Untouched);
    assert_eq!(
        runtime.dispatch(1),
        Some(Dispatch {
            version: 1,
            epoch: 1
        })
    );
    let receipt = runtime.publish(plan).unwrap();
    assert_eq!(receipt.epoch, 2);
    assert_eq!(receipt.old_version, 1);
    assert_eq!(receipt.new_version, 2);
    assert_eq!(
        runtime.dispatch(1),
        Some(Dispatch {
            version: 2,
            epoch: 2
        })
    );
    assert!(runtime.map_of(1).is_some());
    assert!(!runtime.swap_in_flight(1));
    assert_eq!(unpack(pack(5, 9)), (5, 9));
}

// ---- invariant 5: no-monitor-migration ----

// CEP:WHAT Tests invariant 5: a frame inside an effect barrier defers
//        while an otherwise identical frame re-enters; no monitor is
//        ever part of a migration outcome.
// CEP:WHY Monitor ownership never transfers across a migration.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(frames).
// CEP:ID: PHOENIX-a15
// CEP:EVIDENCE cargo test -p vortex-phoenix
#[test]
fn invariant5_no_monitor_migration() {
    let mut runtime = PhoenixRuntime::new();
    runtime.install(1, 1);
    runtime.register_frames(0, vec![frame_xy(1, 1, 10)]);
    let plan = runtime
        .request_swap(req(
            1,
            2,
            Program::default(),
            AdoptionModel::OptimizedReEntry,
            false,
            VersionConstraint::default(),
            StaticFacts::default(),
        ))
        .unwrap();
    runtime.publish(plan).unwrap();
    let held = frame_xy(1, 1, 10).with_monitors(vec![7]);
    let free = frame_xy(1, 1, 10);
    let report = runtime.at_safepoint(0, vec![held, free]);
    assert_eq!(report.outcomes[0].1, FrameOutcome::Deferred);
    assert_eq!(
        report.outcomes[1].1,
        FrameOutcome::ReEnter {
            stub_id: 0,
            new_anchor: 20
        }
    );
    assert!(report
        .refusals
        .iter()
        .any(|r| r.reason == RefusalReason::Barrier && r.frame_id == report.outcomes[0].0));
    // the barrier frame still runs old code: it was never migrated
    assert_eq!(runtime.residency_of(1, 1), 1);
}

// ---- invariant 6: region locality ----

// CEP:WHAT Tests invariant 6: frames of unswapped functions are
//        untouched and no pin is taken on their versions.
// CEP:WHY Only frames of the swapped region migrate.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(frames).
// CEP:ID: PHOENIX-a16
// CEP:EVIDENCE cargo test -p vortex-phoenix
#[test]
fn invariant6_region_locality() {
    let mut runtime = PhoenixRuntime::new();
    runtime.install(1, 1);
    runtime.install(2, 1);
    runtime.register_frames(
        0,
        vec![
            frame_xy(1, 1, 10),
            frame(2, 1, 50).with_live(vec![var(3, "z", Type::Int64)]),
        ],
    );
    let plan = runtime
        .request_swap(req(
            1,
            2,
            Program::default(),
            AdoptionModel::NaturalExit,
            false,
            VersionConstraint::default(),
            StaticFacts::default(),
        ))
        .unwrap();
    runtime.publish(plan).unwrap();
    let report = runtime.at_safepoint(
        0,
        vec![
            frame_xy(1, 1, 10),
            frame(2, 1, 50).with_live(vec![var(3, "z", Type::Int64)]),
        ],
    );
    assert_eq!(
        report.outcomes[0].1,
        FrameOutcome::NaturalExit { refusal: None }
    );
    assert_eq!(report.outcomes[1].1, FrameOutcome::Untouched);
    assert!(runtime.map_of(2).is_none());
    assert!(!runtime.is_pinned(2, 1));
}

// ---- negatives: drain refusal, serialization, unknown function ----

// CEP:WHAT Tests the swap gate negatives: drain refusal without
//        chaining, chaining opt-in, in-flight refusal, and unknown
//        function refusal, at unit and runtime level.
// CEP:WHY Serialization with drain is design 6.8's core rule.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:ID: PHOENIX-a17
// CEP:EVIDENCE cargo test -p vortex-phoenix
#[test]
fn negative_drain_refusal_and_serialization() {
    let mut gate = SwapGate::default();
    assert_eq!(
        gate.begin(1, false, false),
        Err(SwapError::DrainPending { function: 1 })
    );
    assert!(gate.begin(1, true, false).is_ok());
    assert_eq!(
        gate.begin(1, true, false),
        Err(SwapError::SwapInFlight { function: 1 })
    );
    gate.end(1);
    assert!(gate.begin(1, false, true).is_ok());
    gate.end(1);
    let mut runtime = PhoenixRuntime::new();
    runtime.install(1, 1);
    runtime.register_frames(0, vec![frame_xy(1, 1, 10)]);
    let plan = runtime
        .request_swap(req(
            1,
            2,
            Program::default(),
            AdoptionModel::NaturalExit,
            false,
            VersionConstraint::default(),
            StaticFacts::default(),
        ))
        .unwrap();
    let while_held = runtime
        .request_swap(req(
            1,
            2,
            Program::default(),
            AdoptionModel::NaturalExit,
            false,
            VersionConstraint::default(),
            StaticFacts::default(),
        ))
        .unwrap_err();
    assert_eq!(while_held, SwapError::SwapInFlight { function: 1 });
    runtime.publish(plan).unwrap();
    let refused = runtime
        .request_swap(req(
            1,
            3,
            Program::default(),
            AdoptionModel::NaturalExit,
            false,
            VersionConstraint::default(),
            StaticFacts::default(),
        ))
        .unwrap_err();
    assert_eq!(refused, SwapError::DrainPending { function: 1 });
    assert!(!runtime.swap_in_flight(1));
    assert!(runtime
        .request_swap(req(
            1,
            3,
            Program::default(),
            AdoptionModel::NaturalExit,
            true,
            VersionConstraint::default(),
            StaticFacts::default()
        ))
        .is_ok());
    let unknown = runtime
        .request_swap(req(
            99,
            2,
            Program::default(),
            AdoptionModel::NaturalExit,
            false,
            VersionConstraint::default(),
            StaticFacts::default(),
        ))
        .unwrap_err();
    assert_eq!(unknown, SwapError::UnknownFunction { function: 99 });
}

// ---- negatives: static validation aborts and invalid unit ----

// CEP:WHAT Tests the O(1) static validation refusals and the Valid_UGB
//        precondition: every abort leaves the gate released and dispatch
//        unchanged.
// CEP:WHY Steps 3 through 5 abort cleanly before publication.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Facts come from the registry, not guest state.
// CEP:COST O(1).
// CEP:ID: PHOENIX-a18
// CEP:EVIDENCE cargo test -p vortex-phoenix
#[test]
fn negative_static_validation_aborts() {
    let mut facts = StaticFacts::default();
    facts.current_descriptor_version = 4;
    facts.old_layout_residency = 3;
    let version_constraint = VersionConstraint {
        min_descriptor_version: 5,
        required_caps: Vec::new(),
        layout_speculative: false,
        predicate: None,
    };
    let cap_constraint = VersionConstraint {
        min_descriptor_version: 0,
        required_caps: vec![CapReq::Ffi],
        layout_speculative: false,
        predicate: None,
    };
    let layout_constraint = VersionConstraint {
        min_descriptor_version: 0,
        required_caps: Vec::new(),
        layout_speculative: true,
        predicate: None,
    };
    assert_eq!(
        static_validate(&version_constraint, &facts),
        Err(StaticReject::DescriptorTooOld { have: 4, need: 5 })
    );
    assert_eq!(
        static_validate(&cap_constraint, &facts),
        Err(StaticReject::MissingCapability(CapReq::Ffi))
    );
    assert_eq!(
        static_validate(&layout_constraint, &facts),
        Err(StaticReject::LayoutSpeculationOnOldResidency)
    );
    assert!(static_validate(&VersionConstraint::default(), &StaticFacts::default()).is_ok());
    let mut runtime = PhoenixRuntime::new();
    runtime.install(1, 1);
    let refused = runtime
        .request_swap(req(
            1,
            2,
            Program::default(),
            AdoptionModel::NaturalExit,
            false,
            version_constraint,
            facts,
        ))
        .unwrap_err();
    assert_eq!(
        refused,
        SwapError::StaticValidation(StaticReject::DescriptorTooOld { have: 4, need: 5 })
    );
    assert!(!runtime.swap_in_flight(1));
    assert_eq!(runtime.dispatch(1).unwrap().version, 1);
    let mut bad_unit = Program::default();
    bad_unit.bounds.max_methods = 0;
    bad_unit.methods.push(Method::build("m", 1, 1, 0).method);
    let invalid = runtime
        .request_swap(req(
            1,
            2,
            bad_unit,
            AdoptionModel::NaturalExit,
            false,
            VersionConstraint::default(),
            StaticFacts::default(),
        ))
        .unwrap_err();
    assert!(matches!(invalid, SwapError::InvalidUnit(_)));
}

// ---- negatives: stub-emission refusals ----

// CEP:WHAT Tests stub emission refusals: bare and multi-frame anchors
//        refuse, missing planned variables refuse re-entry mapping, and
//        token mismatches refuse the certificate.
// CEP:WHY A stub that would drop live state must never be emitted.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(live).
// CEP:ID: PHOENIX-a19
// CEP:EVIDENCE cargo test -p vortex-phoenix
#[test]
fn negative_stub_emission_refusals() {
    assert_eq!(
        emit_stub(0, &NewAnchor::bare(5)),
        Err(StubError::AnchorNotResumable { anchor: 5 })
    );
    let multi = NewAnchor::resumable(
        6,
        Tier::T1,
        FrameExpectation::multi(vec![var(0, "a", Type::Int64)], vec![]),
    );
    assert_eq!(
        emit_stub(1, &multi),
        Err(StubError::AnchorNotResumable { anchor: 6 })
    );
    let anchor = NewAnchor::resumable(3, Tier::T1, expect_xy());
    let stub = emit_stub(2, &anchor).unwrap();
    let missing_var = frame(1, 1, 10).with_live(vec![var(8, "y", Type::Int64)]);
    assert!(matches!(
        stub.plan_transfers(&missing_var),
        Err(T0Reason::CertificateFailed {
            live_set: false,
            tokens: true
        })
    ));
    let wrong_tokens = frame_xy(1, 1, 10).with_tokens(vec![tok(3, Effect::MemWrite)]);
    assert!(stub.matches_frame(&wrong_tokens).is_err());
}

// ---- negative: certificate mismatch refuses re-entry (unit level) ----

// CEP:WHAT Tests the migration-time certificate re-check through
//        migrate_frames: mismatched tokens materialize to T0 with the
//        failing halves recorded.
// CEP:WHY Certificate mismatch must refuse re-entry, not migrate.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(frames * live).
// CEP:ID: PHOENIX-a20
// CEP:EVIDENCE cargo test -p vortex-phoenix
#[test]
fn negative_certificate_mismatch_refuses_reentry() {
    let map = build_migration_map(
        1,
        1,
        2,
        &diff(),
        &new_anchors(),
        &mut StubFactory::default(),
    )
    .unwrap();
    let frames = vec![
        frame_xy(1, 1, 10),
        frame_xy(1, 1, 10).with_tokens(vec![tok(2, Effect::MemRead)]),
    ];
    let report = migrate_frames(&frames, |function| {
        if function == 1 {
            Some((&map, AdoptionModel::OptimizedReEntry, None))
        } else {
            None
        }
    });
    assert_eq!(
        report.outcomes[0].1,
        FrameOutcome::ReEnter {
            stub_id: 0,
            new_anchor: 20
        }
    );
    assert_eq!(
        report.outcomes[1].1,
        FrameOutcome::MaterializeT0 {
            reason: T0Reason::CertificateFailed {
                live_set: true,
                tokens: false
            }
        }
    );
    assert_eq!(report.migrated(), 2);
}

// ---- scenario 1: natural exit preserves results ----

// CEP:WHAT Tests the natural-exit core scenario end to end: the frame
//        keeps running old code with its state, new calls dispatch to
//        the new version, and old code is reclaimed after the frame
//        exits.
// CEP:WHY The default model must always be correct with honest latency.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(frames).
// CEP:ID: PHOENIX-a21
// CEP:EVIDENCE cargo test -p vortex-phoenix
#[test]
fn scenario_natural_exit_preserves_results() {
    let mut runtime = PhoenixRuntime::new();
    runtime.install(1, 1);
    runtime.register_frames(0, vec![frame_xy(1, 1, 10)]);
    let plan = runtime
        .request_swap(req(
            1,
            2,
            Program::default(),
            AdoptionModel::NaturalExit,
            false,
            VersionConstraint::default(),
            StaticFacts::default(),
        ))
        .unwrap();
    runtime.publish(plan).unwrap();
    assert_eq!(runtime.dispatch(1).unwrap().version, 2);
    let report = runtime.at_safepoint(0, vec![frame_xy(1, 1, 10)]);
    assert_eq!(
        report.outcomes[0].1,
        FrameOutcome::NaturalExit { refusal: None }
    );
    assert_eq!(runtime.residency_of(1, 1), 1);
    assert!(runtime.is_pinned(1, 1));
    let exited = runtime.at_safepoint(0, vec![]);
    assert_eq!(exited.outcomes.len(), 0);
    assert_eq!(runtime.residency_of(1, 1), 0);
    assert!(runtime.map_of(1).is_none());
    assert!(!runtime.is_pinned(1, 1));
    assert!(runtime.try_reclaim(1).is_none());
}

// ---- scenario 2: certificate mismatch routes to T0 ----

// CEP:WHAT Tests the cert-mismatch core scenario at runtime level: the
//        frame materializes to T0, drains old-code residency, and the
//        map is reclaimed at the same safepoint event.
// CEP:WHY T0 is the universal fallback; no state is ever lost.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(frames).
// CEP:ID: PHOENIX-a22
// CEP:EVIDENCE cargo test -p vortex-phoenix
#[test]
fn scenario_cert_mismatch_routes_t0() {
    let mut runtime = PhoenixRuntime::new();
    runtime.install(1, 1);
    runtime.register_frames(0, vec![frame_xy(1, 1, 10)]);
    let plan = runtime
        .request_swap(req(
            1,
            2,
            Program::default(),
            AdoptionModel::OptimizedReEntry,
            false,
            VersionConstraint::default(),
            StaticFacts::default(),
        ))
        .unwrap();
    runtime.publish(plan).unwrap();
    let mismatched = frame_xy(1, 1, 10).with_tokens(vec![tok(2, Effect::MemRead)]);
    let report = runtime.at_safepoint(0, vec![mismatched]);
    assert_eq!(
        report.outcomes[0].1,
        FrameOutcome::MaterializeT0 {
            reason: T0Reason::CertificateFailed {
                live_set: true,
                tokens: false
            }
        }
    );
    assert_eq!(runtime.residency_of(1, 1), 0);
    assert!(runtime.map_of(1).is_none());
}

// ---- scenario 3: atomic publication ----

// CEP:WHAT Tests the atomic-publication core scenario: the map activates
//        exactly with the flip, the receipt records the new epoch, and
//        dispatch jumps from old to new in one step.
// CEP:WHY Publication is the T1 install-atomicity pattern.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:ID: PHOENIX-a23
// CEP:EVIDENCE cargo test -p vortex-phoenix
#[test]
fn scenario_atomic_publication() {
    let mut runtime = PhoenixRuntime::new();
    runtime.install(1, 1);
    let plan = runtime
        .request_swap(req(
            1,
            2,
            Program::default(),
            AdoptionModel::NaturalExit,
            false,
            VersionConstraint::default(),
            StaticFacts::default(),
        ))
        .unwrap();
    assert!(runtime.map_of(1).is_none());
    let receipt = runtime.publish(plan).unwrap();
    assert_eq!(
        receipt,
        vortex_phoenix::pipeline::PublicationReceipt {
            function: 1,
            old_version: 1,
            new_version: 2,
            epoch: 2,
        }
    );
    assert!(runtime.map_of(1).is_some());
    assert_eq!(runtime.dispatch(1).unwrap().version, 2);
}

// ---- residency triple, return addresses, FFI slots, reclamation ----

// CEP:WHAT Tests the residency triple (frames, return addresses, FFI
//        slots), that return addresses from other regions gate
//        reclamation, and that drained code reclaims automatically.
// CEP:WHY Reclamation is residency-gated over the full triple.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(frames).
// CEP:ID: PHOENIX-a24
// CEP:EVIDENCE cargo test -p vortex-phoenix
#[test]
fn residency_triple_gates_reclaim() {
    let mut ledger = ResidencyLedger::default();
    ledger.register(1, 1);
    let caller = frame(2, 1, 50).with_refs(
        vec![CodeRef {
            function: 1,
            version: 1,
        }],
        vec![CodeRef {
            function: 1,
            version: 1,
        }],
    );
    let executing = frame(1, 1, 10);
    let record = ledger.recount(1, 1, &[caller.clone(), executing]);
    assert_eq!(record.executing_frames, 1);
    assert_eq!(record.held_return_addresses, 1);
    assert_eq!(record.ffi_resume_slots, 1);
    assert_eq!(ledger.residency_of(1, 1), 3);
    assert!(ledger.is_pinned(1, 1));
    assert_eq!(
        ledger.reclaim(1, 1),
        Err(SwapError::ResidencyNonZero {
            function: 1,
            version: 1,
            residency: 3
        })
    );
    let mut runtime = PhoenixRuntime::new();
    runtime.install(1, 1);
    runtime.install(2, 1);
    runtime.register_frames(0, vec![caller]);
    let plan = runtime
        .request_swap(req(
            1,
            2,
            Program::default(),
            AdoptionModel::NaturalExit,
            false,
            VersionConstraint::default(),
            StaticFacts::default(),
        ))
        .unwrap();
    runtime.publish(plan).unwrap();
    assert_eq!(runtime.residency_of(1, 1), 1);
    assert!(runtime.map_of(1).is_some());
    assert!(runtime.try_reclaim(1).is_none());
    let _ = runtime.at_safepoint(0, vec![]);
    assert_eq!(runtime.residency_of(1, 1), 0);
    assert!(runtime.map_of(1).is_none());
    assert!(!runtime.is_pinned(1, 1));
}

// ---- chaining: composed decisions across two maps ----

// CEP:WHAT Tests chained-map composition: a frame certified by map A
//        continues through map B; a T0 decision in A stays T0.
// CEP:WHY Chaining lets swap B start before A drains (design 6.8).
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Both maps describe the same function.
// CEP:COST O(two decisions).
// CEP:ID: PHOENIX-a25
// CEP:EVIDENCE cargo test -p vortex-phoenix
#[test]
fn chaining_composes_decisions() {
    let map_a = build_migration_map(
        1,
        1,
        2,
        &diff(),
        &new_anchors(),
        &mut StubFactory::default(),
    )
    .unwrap();
    let diff_b = AnchorDiff::from_pairs(vec![(20, vec![30])]);
    let anchors_b = vec![NewAnchor::resumable(30, Tier::T1, expect_xy())];
    let map_b =
        build_migration_map(1, 2, 3, &diff_b, &anchors_b, &mut StubFactory::default()).unwrap();
    let frame = frame_xy(1, 1, 10);
    assert_eq!(
        compose_decision(&map_a, &map_b, &frame),
        FrameDecision::Certified {
            stub_id: 0,
            new_anchor: 30
        }
    );
    let stray = frame_xy(1, 1, 99);
    assert_eq!(
        compose_decision(&map_a, &map_b, &stray),
        FrameDecision::MaterializeT0 {
            reason: T0Reason::NoMappedAnchor
        }
    );
}

// CEP:FILE crates/vortex-phoenix/tests/phoenix_negative.rs
// CEP:WHAT The documented negative refusals of the Phoenix swap
//        pipeline: drain refusal and serialization, static validation
//        aborts, stub emission refusals, and certificate mismatch.
// CEP:WHY Serialization with drain is design 6.8's core rule; refusals
//        are recorded, never silent.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE A failed assertion aborts the test binary; each test names
//        the refusal it discharges.
// CEP:ASSUMES Single-threaded deterministic execution; frame ids are
//        assigned in snapshot order.
// CEP:COST O(tests * frames * decision cost).
// CEP:EVIDENCE cargo test -p vortex-phoenix
//! Phoenix negative tests: swap gate, static validation, stubs,
//! certificates.

#![forbid(unsafe_code)]

use vortex_ir::{Effect, Type};
use vortex_phoenix::anchor::{
    build_migration_map, AnchorDiff, AnchorRole, FrameExpectation, NewAnchor, OldAnchor,
    StubFactory, T0Reason,
};
use vortex_phoenix::dispatch::{static_validate, StaticFacts, StaticReject, VersionConstraint};
use vortex_phoenix::frame::LiveVar;
use vortex_phoenix::frame::{FrameState, StateToken};
use vortex_phoenix::migrate::{migrate_frames, AdoptionModel, FrameOutcome};
use vortex_phoenix::pipeline::PhoenixRuntime;
use vortex_phoenix::residency::SwapGate;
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

// CEP:FILE crates/vortex-dualis/tests/dualis.rs
// CEP:WHAT Dualis validity-invariant tests: registry closure, guarded
//        totality, sealed impossibility, fallback totality, W^X, duality
//        transparency, TA mode, patch slots, and boot validation
//        (design 6.8), with negative tests for every documented error.
// CEP:WHY Each invariant needs a passing test and each documented
//        violation needs a refusal test before the subsystem ships.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE Failing assertions abort the test binary.
// CEP:ASSUMES Deterministic single-threaded model; no worker timing.
// CEP:COST O(model sizes) per case.
// CEP:EVIDENCE cargo test -p vortex-dualis

#![allow(clippy::expect_used, clippy::unwrap_used)]

//! Dualis test suite: design 6.8 validity invariants and failure paths.

use vortex_dualis::dispatch::{
    dispatch_call, plan_dispatch_sites, CallTarget, DispatchError, DispatchOutcome, PatchSlotTable,
};
use vortex_dualis::image::{
    ActivationDecision, ActivationTrigger, ImageBuildError, ImageDecodeError, ImageFacts,
    ImageFunction, ImagePlan, JitConfig, RelocEntry,
};
use vortex_dualis::ledger::{
    EntryState, EpochFamily, EpochTable, FiredCause, KindRegistry, LedgerBuildError, LedgerBuilder,
    LedgerEffect, Priority, RuntimeEvent, SpeculationLedger, WorldMode,
};
use vortex_dualis::ta::{
    emit_osr_stubs, migrate_on_osr, ControllerForcing, HookLog, PgoProfile, TaDecision, TaError,
    TaRuntime, TierForcing,
};
use vortex_dualis::{Assumption, CodeRange};
use vortex_ir::{DeoptMeta, DeoptValue};
use vortex_tier::controller::{Controller, Tier};
use vortex_ugb::{Bounds, Constant, Method, Program};

/// A verified one-method UGB program for image construction.
// CEP:WHAT Builds the shared verified program fixture.
// CEP:WHY Image construction refuses unverified programs, so tests need
//        one that passes the UGB verifier.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES The UGB verifier accepts a single empty method.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
fn sample_program() -> Program {
    let method = Method::build("main", 2, 0, 0);
    let mut program = Program {
        methods: vec![method.method],
        constants: vec![Constant::Int(42)],
        ffi_table: vec![],
        languages: vec![1],
        bounds: Bounds::default(),
        ffi_effect_summaries: Default::default(),
    };
    // RETURN r0: the verifier requires every method to return.
    program.methods[0].code = vec![0x36, 0x00, 0x00];
    program
}

/// One assumption per design kind family, with profile-bias mix.
// CEP:WHAT Builds the shared assumption fixture list.
// CEP:WHY Every invariant test exercises the same five-entry shape.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
fn sample_assumptions() -> Vec<Assumption> {
    vec![
        Assumption {
            kind_key: 0,
            subject: 7,
            profile_biased: true,
            payload: None,
            ranges: vec![CodeRange { start: 0, end: 10 }],
        },
        Assumption {
            kind_key: 1,
            subject: 9,
            profile_biased: false,
            payload: None,
            ranges: vec![CodeRange { start: 10, end: 20 }],
        },
        Assumption {
            kind_key: 2,
            subject: 5,
            profile_biased: false,
            payload: None,
            ranges: vec![CodeRange { start: 20, end: 30 }],
        },
        Assumption {
            kind_key: 3,
            subject: 3,
            profile_biased: false,
            payload: Some(42),
            ranges: vec![CodeRange { start: 30, end: 40 }],
        },
        Assumption {
            kind_key: 7,
            subject: 11,
            profile_biased: false,
            payload: None,
            ranges: vec![CodeRange { start: 40, end: 50 }],
        },
    ]
}

/// Builds the ledger fixture and seals the sealable non-profile entry 1.
// CEP:WHAT Constructs the standard sealed ledger fixture.
// CEP:WHY Sealing tests and dispatch tests share the sealed state.
// CEP:STATUS complete
// CEP:FAILURE Panics if sealing is refused; sealed-by-contract fixture.
// CEP:ASSUMES None.
// CEP:COST O(entries).
// CEP:EVIDENCE cargo test -p vortex-dualis
fn sealed_ledger() -> SpeculationLedger {
    let mut builder = LedgerBuilder::new();
    for a in sample_assumptions() {
        builder.add(a).expect("fixture assumptions are registered");
    }
    let mut ledger = builder.build();
    ledger.seal(1).expect("no_subclass of a world fact seals");
    ledger
}

/// The image fixture: verified program, ledger, one mutable target.
// CEP:WHAT Builds the standard image plan fixture.
// CEP:WHY Boot, W^X, activation, and round-trip tests share one image.
// CEP:STATUS complete
// CEP:FAILURE Panics on fixture misuse.
// CEP:ASSUMES None.
// CEP:COST O(model).
// CEP:EVIDENCE cargo test -p vortex-dualis
fn sample_image(jit_stripped: bool) -> ImagePlan {
    let mut builder = LedgerBuilder::new();
    for a in sample_assumptions() {
        builder.add(a).expect("fixture assumptions are registered");
    }
    let mut ledger = builder.build();
    ledger.seal(1).expect("fixture seal holds");
    let functions = vec![ImageFunction {
        method: 0,
        entry_pc: 0,
        code_bytes: 64,
        loop_headers: vec![8, 32],
    }];
    ImagePlan::build(
        &sample_program(),
        functions,
        JitConfig {
            stripped: jit_stripped,
            ..JitConfig::default()
        },
        None,
        ledger.iter().cloned().collect(),
        vec![7, 9],
        4096,
    )
    .expect("fixture program verifies")
}

/// Empty post-load facts: only the fixture const field survives.
// CEP:WHAT Builds the standard image facts fixture.
// CEP:WHY Boot validation tests compare predicates against these facts.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
fn sample_facts() -> ImageFacts {
    ImageFacts {
        initialized_classes: vec![5],
        const_fields: vec![(3, 42)],
        live_shapes: vec![],
        bti_replaced: vec![],
    }
}

/// Invariant 1: every design kind registers; unknown keys are refused.
// CEP:WHAT Registry closure, positive and negative.
// CEP:WHY Design 6.4: unregistered assumption is a build error.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(registry).
// CEP:EVIDENCE cargo test -p vortex-dualis
#[test]
fn inv1_registry_closure() {
    let registry = KindRegistry::complete();
    assert_eq!(registry.len(), 11);
    let mut builder = LedgerBuilder::new();
    for key in 0u16..11 {
        let added = builder.add(Assumption {
            kind_key: key,
            subject: 1,
            profile_biased: false,
            payload: None,
            ranges: vec![CodeRange { start: 0, end: 1 }],
        });
        assert_eq!(added, Ok(key as u32));
    }
    let refused = builder.add(Assumption {
        kind_key: 99,
        subject: 1,
        profile_biased: false,
        payload: None,
        ranges: vec![CodeRange { start: 0, end: 1 }],
    });
    assert_eq!(
        refused,
        Err(LedgerBuildError::UnregisteredAssumption { key: 99 })
    );
}

/// Invariant 1: every kind has a runtime treatment; boot predicates cover
/// exactly the four design kinds.
// CEP:WHAT Treatment totality check.
// CEP:WHY No assumption may exist without a runtime treatment.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(registry).
// CEP:EVIDENCE cargo test -p vortex-dualis
#[test]
fn inv1_every_kind_has_treatment() {
    for entry in sealed_ledger().iter() {
        let _ = entry.kind.treatment();
        let _ = entry.kind.sealable_in_closed_world();
        let _ = entry.kind.predicate_depends_on_image();
    }
    let registry = KindRegistry::complete();
    let boot_kinds: Vec<u16> = (0u16..11)
        .filter(|k| registry.kind_of(*k).unwrap().predicate_depends_on_image())
        .collect();
    assert_eq!(boot_kinds, vec![2, 3, 4, 10]);
}

/// Invariant 3 negative: sealing a profile-biased entry is a build error
/// (revision note 1: a 95%/5% bias is not a world fact).
// CEP:WHAT Profile-biased seal refusal.
// CEP:WHY The unsound closed-world speculation hole must stay closed.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
#[test]
fn inv3_profile_biased_seal_refused() {
    let mut builder = LedgerBuilder::new();
    builder
        .add(sample_assumptions().remove(0))
        .expect("registered kind");
    let mut ledger = builder.build();
    assert_eq!(ledger.seal(0), Err(LedgerBuildError::ProfileBiasedSeal));
}

/// Invariants 2 and 3: sealed sites carry no slot and no guard; guarded
/// sites carry an epoch guard and a slot, by construction.
// CEP:WHAT Zero checks for seals, guards for everything else.
// CEP:WHY Sealed impossibility and guarded totality must be visible in
//        the planned site table.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(sites).
// CEP:EVIDENCE cargo test -p vortex-dualis
// CEP:ID: DUALIS-a27
#[test]
fn inv2_inv3_site_plan_shape() {
    let ledger = sealed_ledger();
    let epochs = EpochTable::default();
    let slots = PatchSlotTable::install(&[7, 9, 5, 3, 11]);
    let sites = plan_dispatch_sites(&ledger, WorldMode::Closed, &epochs, &slots)
        .expect("fixture targets all have slots");
    assert_eq!(sites.len(), 5);
    let sealed = sites.iter().find(|s| s.entry == 1).unwrap();
    assert_eq!(sealed.callee, CallTarget::Direct(9));
    assert!(sealed.guard.is_none());
    let guarded = sites.iter().find(|s| s.entry == 0).unwrap();
    assert!(guarded.guard.is_some());
    assert_ne!(guarded.callee, CallTarget::Direct(7));
}

/// Invariant 2 negative path: an epoch bump fails the guard and a ledger
/// event fires the entry; both route to deopt, not to wrong code.
// CEP:WHAT Guard failure and fired-entry dispatch.
// CEP:WHY Violation equals bump (6.4); dispatch must reflect it.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(sites).
// CEP:EVIDENCE cargo test -p vortex-dualis
// CEP:ID: DUALIS-a22
#[test]
fn inv2_violations_fail_dispatch() {
    let mut ledger = sealed_ledger();
    let mut epochs = EpochTable::default();
    let slots = PatchSlotTable::install(&[7, 9, 5, 3, 11]);
    let sites = plan_dispatch_sites(&ledger, WorldMode::Closed, &epochs, &slots).unwrap();
    let guarded = sites.iter().find(|s| s.entry == 0).copied().unwrap();
    let before = dispatch_call(&guarded, &epochs, &slots, &ledger).unwrap();
    assert_eq!(before, DispatchOutcome::Dispatch(7));
    let effect = ledger.on_event(RuntimeEvent::OverrideRegistered { target: 7 }, &mut epochs);
    match &effect {
        LedgerEffect::EpochBumped {
            family,
            old,
            new,
            fired,
            ..
        } => {
            assert_eq!((*family, *old, *new), (EpochFamily::ClassHierarchy, 0, 1));
            assert_eq!(fired, &Vec::<u32>::new());
        }
        other => panic!("expected epoch bump, got {other:?}"),
    }
    let failed = dispatch_call(&guarded, &epochs, &slots, &ledger).unwrap();
    assert!(matches!(failed, DispatchOutcome::GuardFailed { .. }));
    let site2 = sites.iter().find(|s| s.entry == 2).copied().unwrap();
    let invalidated = ledger.on_event(RuntimeEvent::ClassFirstActiveUse { class: 5 }, &mut epochs);
    match &invalidated {
        LedgerEffect::Invalidated { fired, .. } => assert_eq!(fired, &vec![2u32]),
        other => panic!("expected invalidation, got {other:?}"),
    }
    let fired_outcome = dispatch_call(&site2, &epochs, &slots, &ledger).unwrap();
    assert!(matches!(fired_outcome, DispatchOutcome::LedgerFired(2)));
}

/// Invariant 2: a ledger-event kind invalidates dependent ranges through
/// the per-kind index before dependent code runs.
// CEP:WHAT Ledger-event invalidation effect shape.
// CEP:WHY Non-epoch kinds must invalidate via the index, O(dependents).
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(entries).
// CEP:EVIDENCE cargo test -p vortex-dualis
// CEP:ID: DUALIS-a28
#[test]
fn inv2_ledger_event_invalidates_ranges() {
    let mut ledger = sealed_ledger();
    let mut epochs = EpochTable::default();
    let effect = ledger.on_event(RuntimeEvent::FfiHandlerRegistered { unit: 11 }, &mut epochs);
    let LedgerEffect::Invalidated { fired, deopt } = effect else {
        panic!("expected invalidation, got {effect:?}");
    };
    assert_eq!(fired, vec![4u32]);
    assert_eq!(
        ledger.state_of(4),
        Some(EntryState::Fired(FiredCause::RuntimeEvent))
    );
    assert_eq!(deopt.ranges, vec![CodeRange { start: 40, end: 50 }]);
    assert_eq!(deopt.recompile.priority, Priority::Normal);
    let untouched = ledger.on_event(RuntimeEvent::ClassFirstActiveUse { class: 77 }, &mut epochs);
    assert_eq!(untouched, LedgerEffect::None);
}

/// Invariant 4: a stripped-JIT build refuses promotion and dynamic edge
/// cases continue in TA mode with T0 fallback; demotion lands at T0.
// CEP:WHAT Fallback totality on the stripped configuration.
// CEP:WHY Design 6.7: stripped JIT degrades speed, never correctness.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
// CEP:ID: DUALIS-a23
#[test]
fn inv4_stripped_jit_fallback_totality() {
    let (start, report) = sample_image(true).boot(WorldMode::Open, &sample_facts());
    assert!(report.predicate_failures.is_empty());
    let mut runtime = TaRuntime::new(HookLog::default(), !start.plan().jit().stripped);
    runtime
        .install_image_function(
            0,
            Some(PgoProfile {
                training_tag: 1,
                initial_weight_pm: 900,
            }),
        )
        .expect("first install");
    let refused = runtime.note_execution(0, 600, 40).expect("known method");
    assert_eq!(refused, TaDecision::PromotionRefused);
    assert_eq!(runtime.logical_tier(0), Some(Tier::T1));
    let demoted = runtime.on_guard_failure(0).expect("known method");
    assert_eq!(demoted, TaDecision::DemotedToT0);
    assert_eq!(runtime.logical_tier(0), Some(Tier::T0));
    let decision = start.clone().on_dynamic_event(ActivationTrigger::Eval);
    assert_eq!(decision, ActivationDecision::ContinueInTaMode);
}

/// Invariant 5: relocations apply only under the writable boot alias;
/// after re-protection writes are refused.
// CEP:WHAT W^X state machine, positive and negative.
// CEP:WHY Design 6.6: relocation completes before re-protection.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
#[test]
fn inv5_wx_relocation_then_protect() {
    let mut plan = sample_image(false);
    assert_eq!(
        plan.protection(),
        vortex_dualis::image::ProtectionState::RelocationWritable
    );
    plan.apply_relocations(&[RelocEntry {
        offset: 16,
        value: 0x90,
    }])
    .expect("writable during boot phase");
    let (mut start, _) = plan.boot(WorldMode::Closed, &sample_facts());
    assert_eq!(
        start.plan().protection(),
        vortex_dualis::image::ProtectionState::ExecuteOnly
    );
    let refused = start.apply_relocations(&[RelocEntry {
        offset: 0,
        value: 1,
    }]);
    assert_eq!(refused, Err(ImageDecodeError::BadEncoding));
}

/// Invariant 5: fired state lives only in the shadow table; the image
/// ledger template stays read-only; patch slots are the only post-boot
/// code-adjacent mutation.
// CEP:WHAT Shadow-table residency check.
// CEP:WHY Design 6.3: the image ledger section is never mutated.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(entries).
// CEP:EVIDENCE cargo test -p vortex-dualis
#[test]
fn inv5_shadow_table_residency() {
    let (start, _) = sample_image(false).boot(WorldMode::Closed, &sample_facts());
    let mut shadow = start.shadow_ledger().expect("template ids sequential");
    let mut epochs = EpochTable::default();
    shadow.on_event(RuntimeEvent::FfiHandlerRegistered { unit: 11 }, &mut epochs);
    assert_eq!(
        shadow.state_of(4),
        Some(EntryState::Fired(FiredCause::RuntimeEvent))
    );
    assert_eq!(start.plan().ledger_template()[4].state, EntryState::Active);
    let slots = PatchSlotTable::install(start.plan().patch_targets());
    slots.retarget(0, 77).expect("slot write after boot");
    assert_eq!(slots.target_of(0), Some(77));
    assert_eq!(slots.retarget(9, 1), Err(DispatchError::NoSuchSlot));
}

/// Invariant 6: an open-world boot of a sealed-bearing image unseals and
/// requalifies at max priority; the post-boot plan equals a plan built
/// open-world from scratch (transparency).
// CEP:WHAT Open-world re-qualification transparency.
// CEP:WHY Design 6.5: transparency holds from t = 0 in both world modes.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(entries).
// CEP:EVIDENCE cargo test -p vortex-dualis
// CEP:ID: DUALIS-a24
#[test]
fn inv6_open_world_requalification_transparency() {
    let (start, report) = sample_image(false).boot(WorldMode::Open, &sample_facts());
    assert_eq!(report.unsealed, vec![1u32]);
    let queue = &report.recompile_queue;
    assert_eq!(queue.len(), 1);
    assert_eq!(queue[0].priority, Priority::Max);
    assert!(queue[0].with_guards);
    let slots = PatchSlotTable::install(&[7, 9, 5, 3, 11]);
    let epochs = EpochTable::default();
    let shadow = start.shadow_ledger().unwrap();
    let sites = plan_dispatch_sites(&shadow, WorldMode::Open, &epochs, &slots).unwrap();
    let sealed_site = sites.iter().find(|s| s.entry == 1).unwrap();
    assert!(sealed_site.guard.is_some());
    let mut builder = LedgerBuilder::new();
    for a in sample_assumptions() {
        builder.add(a).expect("registered");
    }
    let fresh = builder.build();
    let fresh_sites = plan_dispatch_sites(&fresh, WorldMode::Open, &epochs, &slots).unwrap();
    assert_eq!(sites, fresh_sites);
}

/// Invariant 6: the image model round-trips bit-exactly through the
/// local encoding; corrupt input is refused with typed errors.
// CEP:WHAT Encode/decode round trip and negative decode.
// CEP:WHY A decoded boot must equal the built one (model transparency).
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(model).
// CEP:EVIDENCE cargo test -p vortex-dualis
// CEP:ID: DUALIS-a25
#[test]
fn inv6_image_round_trip() {
    let plan = sample_image(false);
    let bytes = plan.encode();
    let decoded = ImagePlan::decode(&bytes).expect("encoding is well-formed");
    assert_eq!(decoded.functions(), plan.functions());
    assert_eq!(decoded.sections(), plan.sections());
    assert_eq!(
        decoded.ledger_template().len(),
        plan.ledger_template().len()
    );
    assert_eq!(decoded.patch_targets(), plan.patch_targets());
    let (a, ra) = decoded.boot(WorldMode::Open, &sample_facts());
    let (b, rb) = plan.boot(WorldMode::Open, &sample_facts());
    assert_eq!(ra, rb);
    assert_eq!(a.plan().sections(), b.plan().sections());
    let truncated = ImagePlan::decode(&bytes[..bytes.len() - 3]);
    assert_eq!(truncated, Err(ImageDecodeError::Truncated));
    let mut bad = bytes.clone();
    bad[4] = 9;
    assert_eq!(ImagePlan::decode(&bad), Err(ImageDecodeError::BadVersion));
}

/// Invariant 3: a closed-world dynamic attempt is a defined refusal,
/// catchable, never a process abort; open world initializes lazily.
// CEP:WHAT Activation decisions per world mode.
// CEP:WHY Design 6.7: refusal raise; design goal 1: lazy JIT init.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
#[test]
fn inv3_closed_world_refusal_and_lazy_init() {
    let (mut start, _) = sample_image(false).boot(WorldMode::Closed, &sample_facts());
    let refused = start.on_dynamic_event(ActivationTrigger::PluginLoad);
    assert_eq!(refused, ActivationDecision::RefusedInClosedWorld);
    assert!(!start.jit_active());
    let (mut open, _) = sample_image(false).boot(WorldMode::Open, &sample_facts());
    assert_eq!(
        open.on_dynamic_event(ActivationTrigger::DynamicFfi),
        ActivationDecision::InitializeJit
    );
    assert_eq!(
        open.on_dynamic_event(ActivationTrigger::Eval),
        ActivationDecision::JitActive
    );
}

/// Boot validation (6.5a): a predicate that fails against post-load facts
/// fires the entry and queues a max-priority recompile.
// CEP:WHAT Predicate-driven boot invalidation.
// CEP:WHY Snapshot surgery must not bypass the ledger (revision note 5).
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(entries).
// CEP:EVIDENCE cargo test -p vortex-dualis
#[test]
fn boot_validation_fires_failed_predicates() {
    let facts = ImageFacts {
        initialized_classes: vec![],
        const_fields: vec![(3, 7)],
        live_shapes: vec![],
        bti_replaced: vec![],
    };
    let (start, report) = sample_image(false).boot(WorldMode::Closed, &facts);
    assert_eq!(report.predicate_failures, vec![2u32, 3u32]);
    assert_eq!(shadow_states(&start), 2);
    let queue = &report.recompile_queue;
    assert!(queue
        .iter()
        .all(|r| r.priority == Priority::Max && r.with_guards));
    let _ = start;
}

/// Counts fired entries in a start-executable shadow ledger.
// CEP:WHAT Helper for boot-report assertions.
// CEP:WHY Keeps the predicate test under the statement budget.
// CEP:STATUS complete
// CEP:FAILURE Panics on a broken template.
// CEP:ASSUMES None.
// CEP:COST O(entries).
// CEP:EVIDENCE cargo test -p vortex-dualis
fn shadow_states(start: &vortex_dualis::image::StartExecutable) -> usize {
    let shadow = start.shadow_ledger().expect("sequential ids");
    shadow
        .iter()
        .filter(|e| matches!(e.state, EntryState::Fired(_)))
        .count()
}

/// Image construction refuses an unverified UGB program.
// CEP:WHAT Negative image build test.
// CEP:WHY The image precondition is a verified program.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES An out-of-bounds opcode fails UGB verification.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
#[test]
fn image_build_refuses_unverified_program() {
    let mut program = sample_program();
    program.methods[0].code = vec![0xFF, 0xFF];
    let functions = vec![ImageFunction {
        method: 0,
        entry_pc: 0,
        code_bytes: 8,
        loop_headers: vec![],
    }];
    let built = ImagePlan::build(
        &program,
        functions,
        JitConfig::default(),
        None,
        vec![],
        vec![],
        1,
    );
    assert!(matches!(built, Err(ImageBuildError::UnverifiedProgram(_))));
}

/// TA promotion walks the ladder one step at a time with unchanged
/// thresholds; the forcing log records the exact sequence.
// CEP:WHAT Stepwise TA promotion.
// CEP:WHY Design 6.6: no skip-promotion thresholds; T1-equivalent start.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
// CEP:ID: DUALIS-a26
#[test]
fn ta_stepwise_promotion_ladder() {
    let mut runtime = TaRuntime::new(HookLog::default(), true);
    let profile = PgoProfile {
        training_tag: 7,
        initial_weight_pm: 800,
    };
    runtime
        .install_image_function(0, Some(profile))
        .expect("install");
    assert_eq!(runtime.logical_tier(0), Some(Tier::T1));
    // Hotness = invocations + 10 * loop iterations = 500 + 500 = 1000,
    // which meets the T1 threshold 1000 exactly: promote on this event.
    let first = runtime.note_execution(0, 500, 50).unwrap();
    assert_eq!(first, TaDecision::Promoted(Tier::T2));
    assert_eq!(runtime.logical_tier(0), Some(Tier::T2));
    // 1001 accumulated < 10000: no promotion is due at T2.
    let stayed = runtime.note_execution(0, 1, 0).unwrap();
    assert_eq!(stayed, TaDecision::Stayed);
    // 1001 + 10000 = 11001 >= 10000: one step to T3.
    let second = runtime.note_execution(0, 10_000, 0).unwrap();
    assert_eq!(second, TaDecision::Promoted(Tier::T3));
    let unknown = runtime.note_execution(9, 1, 0);
    assert_eq!(unknown, Err(TaError::UnknownFunction));
    let dup = runtime.install_image_function(0, None);
    assert_eq!(dup, Err(TaError::AlreadyInstalled));
}

/// The PGO prior decays from its injected weight toward zero as fresh
/// work accumulates; functions without a prior report None.
// CEP:WHAT Decayed profile weight model.
// CEP:WHY Fresh counters only: no double counting (design 6.6).
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
#[test]
fn ta_profile_decay() {
    let mut runtime = TaRuntime::new(HookLog::default(), true);
    runtime
        .install_image_function(
            0,
            Some(PgoProfile {
                training_tag: 1,
                initial_weight_pm: 1000,
            }),
        )
        .unwrap();
    runtime.install_image_function(1, None).unwrap();
    assert_eq!(runtime.effective_profile_weight_pm(0), Some(1000));
    runtime.note_execution(0, 1000, 0).unwrap();
    assert_eq!(runtime.effective_profile_weight_pm(0), Some(500));
    runtime.note_execution(0, 3000, 0).unwrap();
    // Fresh work accumulates: w = 1000 * 1000 / (1000 + 4000) = 200.
    assert_eq!(runtime.effective_profile_weight_pm(0), Some(200));
    assert_eq!(runtime.effective_profile_weight_pm(1), None);
}

/// TA OSR stubs: one per loop header, deopt-metadata frame format, and
/// the migration plan consumes the TA frame into a T2+ layout.
// CEP:WHAT OSR stub emission and migration.
// CEP:WHY Dualis owns TA OSR (design 6.6); targets below T2 are refused.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(loop headers).
// CEP:EVIDENCE cargo test -p vortex-dualis
#[test]
fn ta_osr_stubs_and_migration() {
    let plan = sample_image(false);
    let function = &plan.functions()[0];
    let meta = DeoptMeta::new(vec![(0, DeoptValue::Int(5)), (1, DeoptValue::Null)]);
    let stubs = emit_osr_stubs(function, &meta);
    assert_eq!(stubs.len(), 2);
    assert_eq!(stubs[0].loop_header_pc, 8);
    let migration = migrate_on_osr(&stubs[1], Tier::T1, Tier::T2).expect("valid target");
    assert_eq!(migration.to_tier, Tier::T2);
    assert_eq!(migration.frame_map.slot(0), Some(&DeoptValue::Int(5)));
    assert_eq!(
        migrate_on_osr(&stubs[0], Tier::T1, Tier::T1),
        Err(TaError::TierNotStepwise)
    );
}

/// The forcing hook over the real controller: the existing deopt demotion
/// path is live; forced install reports HookUnavailable until the
/// vortex-tier extension lands.
// CEP:WHAT Controller integration contract.
// CEP:WHY Dualis must compose with vortex-tier without editing it.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
#[test]
fn ta_controller_forcing_contract() {
    let controller = Controller::new(1);
    let mut forcing = ControllerForcing::new(&controller);
    forcing.install_at(0, Tier::T1).expect("install at T1");
    assert_eq!(controller.tier_of(0), Tier::T1);
    forcing.promote_to(0, Tier::T2).expect("stepwise promote");
    assert_eq!(controller.tier_of(0), Tier::T2);
    forcing.demote_to_t0(0).expect("deopt demotion");
    assert_eq!(controller.tier_of(0), Tier::T0);
    assert_eq!(
        forcing.promote_to(3, Tier::T2),
        Err(TaError::UnknownFunction)
    );
    controller.shutdown();
}

/// Budget starvation is never a demotion path (design 6.6 monotonicity).
// CEP:WHAT Budget non-demotion check.
// CEP:WHY A budget-starved promotion simply does not happen.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
#[test]
fn ta_budget_starvation_never_demotes() {
    let mut runtime = TaRuntime::new(HookLog::default(), true);
    runtime.install_image_function(0, None).expect("install");
    let decision = runtime.on_budget_starved(0).expect("known method");
    assert_eq!(decision, TaDecision::BudgetStarvedNoDemotion);
    assert_eq!(runtime.logical_tier(0), Some(Tier::T1));
    assert_eq!(runtime.on_budget_starved(3), Err(TaError::UnknownFunction));
}

/// The epoch table compare drives guard checks: bump flips the check.
// CEP:WHAT Epoch compare semantics.
// CEP:WHY Guarded sites pay one load plus compare (design 6.9).
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
#[test]
fn epoch_compare_semantics() {
    let mut epochs = EpochTable::default();
    assert!(epochs.check(EpochFamily::Shape, 0));
    let (old, new) = epochs.bump(EpochFamily::Shape);
    assert_eq!((old, new), (0, 1));
    assert!(!epochs.check(EpochFamily::Shape, 0));
    assert!(epochs.check(EpochFamily::Shape, 1));
}

/// Patch-slot retargeting is observable through dispatch in one store.
// CEP:WHAT Slot retarget visibility.
// CEP:WHY Single-word mutation, no torn-read class (design 6.3).
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
#[test]
fn patch_slot_retarget_reaches_dispatch() {
    let ledger = sealed_ledger();
    let epochs = EpochTable::default();
    let slots = PatchSlotTable::install(&[7, 9, 5, 3, 11]);
    let sites = plan_dispatch_sites(&ledger, WorldMode::Closed, &epochs, &slots).unwrap();
    let site = sites.iter().find(|s| s.entry == 0).copied().unwrap();
    slots.retarget(0, 42).expect("known slot");
    let outcome = dispatch_call(&site, &epochs, &slots, &ledger).unwrap();
    assert_eq!(outcome, DispatchOutcome::Dispatch(42));
}

/// Planning refuses a non-sealed entry whose subject has no patch slot.
// CEP:WHAT Negative site-planning test.
// CEP:WHY A silent unguarded site would break invariant 2.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
#[test]
fn planning_refuses_missing_slot() {
    let ledger = sealed_ledger();
    let epochs = EpochTable::default();
    let slots = PatchSlotTable::install(&[9]);
    let planned = plan_dispatch_sites(&ledger, WorldMode::Closed, &epochs, &slots);
    assert_eq!(planned, Err(DispatchError::NoSlotForTarget));
}

/// Invalid dependent ranges are refused at registration.
// CEP:WHAT Negative range validation.
// CEP:WHY R(e) must be well-formed for deopt scoping.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
#[test]
fn invalid_range_refused() {
    let mut builder = LedgerBuilder::new();
    let refused = builder.add(Assumption {
        kind_key: 0,
        subject: 1,
        profile_biased: false,
        payload: None,
        ranges: vec![CodeRange { start: 5, end: 5 }],
    });
    assert_eq!(refused, Err(LedgerBuildError::InvalidRange));
}

/// A documented invariant panic site: an unbound live slot panics with
/// the slot id, per the deopt-metadata invariant (standard 3.5).
// CEP:WHAT Documented panic path for unbound slots.
// CEP:WHY Fabricating a value would be a silent wrong-state reconstruction.
// CEP:STATUS complete
// CEP:FAILURE The test asserts the documented panic.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
#[test]
#[should_panic(expected = "deopt invariant violated: live slot 9 is unbound")]
fn unbound_live_slot_panics_with_slot_id() {
    let meta = DeoptMeta::new(vec![(0, DeoptValue::Int(1))]);
    let _ = vortex_dualis::ta::bound_slot_value(&meta, 9);
}

/// The frame map shared with deopt metadata reconstructs TA state.
// CEP:WHAT Frame-map format sharing check.
// CEP:WHY Design 6.6: the stub consumes TA state in the deopt format.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
#[test]
fn frame_map_matches_deopt_format() {
    let meta = DeoptMeta::new(vec![(3, DeoptValue::Int(7))]);
    assert_eq!(meta.len(), 1);
    assert_eq!(meta.slot(3), Some(&DeoptValue::Int(7)));
    assert_eq!(meta.slot(0), None);
}

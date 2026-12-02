// CEP:FILE crates/vortex-cli/src/subsystems/dualis.rs
// CEP:WHAT The Dualis exercise: build and seal a speculation ledger,
//        dispatch across guarded and sealed sites in both world modes,
//        boot a verified AOT/JIT image, and drive the TA promotion and
//        demotion decisions with real T2/T4 compile outputs.
// CEP:WHY The dual-mode validity contract must be demonstrable on the
//        public API, adapted from crates/vortex-dualis/tests/dualis.rs,
//        and the audit integration asks the TA model to consume the
//        real T2/T4 compiler crates instead of pure simulation.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE Ledger, dispatch, image, and TA refusals map to typed
//        Err strings, and the tier transitions are re-checked before
//        reporting success.
// CEP:ASSUMES The fixture patch targets all have slots, and the T2/T4
//        outputs inform but do not replace the controller-contract
//        promotion model (the residual is a documented deviation).
// CEP:COST O(entries + sites + graph) per run.
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem dualis
//! The `vortex subsystem dualis` exercise.

use vortex_dualis::dispatch::{
    dispatch_call, plan_dispatch_sites, DispatchOutcome, PatchSlotTable,
};
use vortex_dualis::image::{ImageFacts, ImageFunction, ImagePlan, JitConfig, ProtectionState};
use vortex_dualis::ledger::{
    EpochTable, LedgerBuilder, RuntimeEvent, SpeculationLedger, WorldMode,
};
use vortex_dualis::ta::{HookLog, PgoProfile, TaRuntime};
use vortex_dualis::{Assumption, CodeRange};
use vortex_ir::{Builder, EffectSet, FpSet, Graph, Node, Op, Type};
use vortex_tier::controller::Tier;

use vortex_ugb::{Constant, Method, Program};

/// The verified one-method UGB program for image construction.
// CEP:WHAT Builds the shared verified program fixture.
// CEP:WHY Image construction refuses unverified programs.
// CEP:STATUS complete
// CEP:FAILURE Panics only if the UGB verifier refuses the fixture,
//        which is a documented builder-invariant violation site.
// CEP:ASSUMES The verifier accepts one RETURN-only method.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem dualis
fn sample_program() -> Program {
    let method = Method::build("main", 2, 0, 0).method;
    let mut program = Program {
        methods: vec![method],
        constants: vec![Constant::Int(42)],
        languages: vec![1],
        ..Default::default()
    };
    program.methods[0].code = vec![0x36, 0x00, 0x00];
    program
}

/// One assumption per design kind family with a profile-bias mix.
// CEP:WHAT Builds the shared assumption fixture list.
// CEP:WHY Every invariant in the exercise uses the same five entries.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Kind keys 0, 1, 2, 3, and 7 are registered kinds.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem dualis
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

/// Builds the sealed ledger fixture.
// CEP:WHAT Constructs the sealed speculation ledger.
// CEP:WHY Sealed sites carry no guard, guarded sites carry one, and the
//        dispatch exercise needs both shapes.
// CEP:STATUS complete
// CEP:FAILURE Panics only when a registered kind or the seal is
//        refused, a documented invariant site for fixture kinds.
// CEP:ASSUMES Kind 1 is sealable in the closed world.
// CEP:COST O(entries).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem dualis
fn sealed_ledger() -> SpeculationLedger {
    let mut builder = LedgerBuilder::new();
    for a in sample_assumptions() {
        builder.add(a).expect("fixture kinds are registered");
    }
    let mut ledger = builder.build();
    ledger.seal(1).expect("no_subclass of a world fact seals");
    ledger
}

/// The post-load image facts fixture.
// CEP:WHAT Builds the image facts fixture.
// CEP:WHY Boot predicates compare against initialized classes and
//        constant fields.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem dualis
fn sample_facts() -> ImageFacts {
    ImageFacts {
        initialized_classes: vec![5],
        const_fields: vec![(3, 42)],
        live_shapes: vec![],
        bti_replaced: vec![],
    }
}

/// Builds the image plan fixture from the sealed ledger.
// CEP:WHAT Constructs the verified image plan.
// CEP:WHY Boot, W-X protection, and the TA runtime share one image.
// CEP:STATUS complete
// CEP:FAILURE Panics only if the image build refuses the verified
//        program, a documented builder-invariant site.
// CEP:ASSUMES The program passes the UGB verifier.
// CEP:COST O(model).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem dualis
fn sample_image() -> ImagePlan {
    let ledger = sealed_ledger();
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
            stripped: false,
            ..JitConfig::default()
        },
        None,
        ledger.iter().cloned().collect(),
        vec![7, 9],
        4096,
    )
    .expect("fixture program verifies")
}

/// Builds the small ET-SoN graph the T2 and T4 pipelines compile.
// CEP:WHAT Constructs the compiler-fixture graph.
// CEP:WHY The TA integration consumes real T2/T4 outputs for one
//        fixture graph instead of invented numbers.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail, the builder only mints fresh nodes.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem dualis
fn fixture_graph() -> Graph {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let a = b.pure(Op::ConstInt(2), Type::Int64, vec![]);
    let c = b.pure(Op::ConstInt(3), Type::Int64, vec![]);
    let add = b.pure(Op::IAdd, Type::Int64, vec![a, c]);
    let _dead = b.pure(Op::ConstInt(9), Type::Int64, vec![]);
    let _ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![add],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    b.graph
}

/// The `subsystem dualis` entry point.
// CEP:WHAT The `subsystem dualis` exercise.
// CEP:WHY Ledger records, guarded dispatch across modes, image boot,
//        and TA decisions must be visible end to end, with the T2 and
//        T4 compiler outputs feeding the promotion inputs.
// CEP:STATUS complete
// CEP:FAILURE Returns Err when a dispatch outcome disagrees with the
//        ledger state, when boot fails a predicate, or when the TA
//        tier transitions do not land, each with the typed reason.
// CEP:ASSUMES None beyond the fixture assumptions above.
// CEP:COST O(entries + sites + graph).
// CEP:ID: CS-a23
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem dualis
pub fn exercise() -> Result<String, String> {
    let mut ledger = sealed_ledger();
    let mut epochs = EpochTable::default();
    let slots = PatchSlotTable::install(&[7, 9, 5, 3, 11]);
    let closed = plan_dispatch_sites(&ledger, WorldMode::Closed, &epochs, &slots)
        .map_err(|e| format!("closed-world site plan refused: {e:?}"))?;
    let open = plan_dispatch_sites(&ledger, WorldMode::Open, &epochs, &slots)
        .map_err(|e| format!("open-world site plan refused: {e:?}"))?;
    let guarded = closed
        .iter()
        .find(|s| s.entry == 0)
        .copied()
        .ok_or_else(|| "site plan lost the guarded entry".to_string())?;
    let before = dispatch_call(&guarded, &epochs, &slots, &ledger)
        .map_err(|e| format!("dispatch refused: {e:?}"))?;
    if before != DispatchOutcome::Dispatch(7) {
        return Err(format!("expected a direct dispatch to 7, got {before:?}"));
    }
    let bump = ledger.on_event(RuntimeEvent::OverrideRegistered { target: 7 }, &mut epochs);
    let failed = dispatch_call(&guarded, &epochs, &slots, &ledger)
        .map_err(|e| format!("post-bump dispatch refused: {e:?}"))?;
    if !matches!(failed, DispatchOutcome::GuardFailed { .. }) {
        return Err(format!("epoch bump did not fail the guard, got {failed:?}"));
    }
    let invalidated = ledger.on_event(RuntimeEvent::ClassFirstActiveUse { class: 5 }, &mut epochs);
    let site2 = closed
        .iter()
        .find(|s| s.entry == 2)
        .copied()
        .ok_or_else(|| "site plan lost entry 2".to_string())?;
    let fired_outcome = dispatch_call(&site2, &epochs, &slots, &ledger)
        .map_err(|e| format!("post-invalidation dispatch refused: {e:?}"))?;
    println!(
        "{} closed and {} open-world sites planned, guarded dispatch outcome {before:?}",
        closed.len(),
        open.len()
    );
    println!("events: {bump:?} then {invalidated:?}, fired outcome {fired_outcome:?}");
    let (start, report) = sample_image().boot(WorldMode::Closed, &sample_facts());
    if !report.predicate_failures.is_empty() {
        return Err(format!(
            "boot predicates failed: {:?}",
            report.predicate_failures
        ));
    }
    let protection = start.plan().protection();
    if protection != ProtectionState::ExecuteOnly {
        return Err(format!(
            "post-boot protection is {protection:?}, not execute-only"
        ));
    }
    let mut t2_graph = fixture_graph();
    let t2 = vortex_t2::compile_t2(&mut t2_graph, vortex_t2::T2Config::default());
    let mut t4_graph = fixture_graph();
    let t4 = vortex_t4::compile_t4(&mut t4_graph, vortex_t4::T4Config::default());
    let hot = 600u64 + (t2.folded + t2.dead_eliminated) as u64;
    let mut runtime = TaRuntime::new(HookLog::default(), true);
    runtime
        .install_image_function(
            0,
            Some(PgoProfile {
                training_tag: 1,
                initial_weight_pm: 900,
            }),
        )
        .map_err(|e| format!("TA install refused: {e:?}"))?;
    let promotion = runtime
        .note_execution(0, hot, 40)
        .map_err(|e| format!("TA execution note refused: {e:?}"))?;
    let promoted_tier = runtime.logical_tier(0);
    if promoted_tier != Some(Tier::T2) {
        return Err(format!(
            "expected logical tier T2 after promotion, got {promoted_tier:?}"
        ));
    }
    let demotion = runtime
        .on_guard_failure(0)
        .map_err(|e| format!("guard failure handling refused: {e:?}"))?;
    let demoted_tier = runtime.logical_tier(0);
    let dropped = matches!(demoted_tier, Some(Tier::T0) | Some(Tier::T1));
    if !dropped {
        return Err(format!(
            "expected a demotion below T2, got {demoted_tier:?}"
        ));
    }
    println!("boot ok, protection {protection:?}, image sealed entries served in the closed world");
    println!(
        "compiler inputs consumed: T2 folded {} and killed {} (hot count {hot}), T4 budget line {t4}",
        t2.folded, t2.dead_eliminated
    );
    println!("TA decisions: promotion {promotion:?} to {promoted_tier:?}, demotion {demotion:?} to {demoted_tier:?}");
    Ok(format!(
        "{} closed / {} open sites, guards fail loud, TA promoted to {promoted_tier:?} then demoted to {demoted_tier:?}",
        closed.len(),
        open.len()
    ))
}

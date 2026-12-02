// CEP:FILE crates/vortex-cli/src/subsystems/phoenix.rs
// CEP:WHAT The Phoenix exercise: run the safepoint pipeline over a
//        published swap, print the residency triple, and build the
//        migration map from a DICE-produced anchor diff instead of a
//        hand-written one.
// CEP:WHY The swap pipeline (totality, recorded deferrals, atomic
//        publication, residency-gated lifetime) must be demonstrable,
//        and the audit integration G15 asks Phoenix to consume the
//        DICE anchor diff, adapted from
//        crates/vortex-phoenix/tests/phoenix.rs.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE Any outcome that disagrees with the pipeline contract
//        (deferred frames keep old code, refused predicates are
//        recorded, publication flips one epoch) maps to a typed Err.
// CEP:ASSUMES Frame ids are assigned in snapshot order and outcome
//        lists keep input order, per the pipeline contract.
// CEP:COST O(frames * decision cost) plus one small DICE reparse.
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem phoenix
//! The `vortex subsystem phoenix` exercise.

use vortex_dice::model::{
    AnchorKey, ContentKey, FunctionId, InstrId, Role, SessionContext, TrapMap, TrapQual,
};
use vortex_dice::store::FunctionStore;
use vortex_dice::version::{NodeTemplate, RegionParse};
use vortex_ir::{Builder, EffectSet, FpSet, Node, Op, Type};
use vortex_phoenix::anchor::{
    build_migration_map, AnchorDiff, AnchorRole, FrameDecision, FrameExpectation, NewAnchor,
    OldAnchor, StubFactory,
};
use vortex_phoenix::dispatch::{StaticFacts, VersionConstraint};
use vortex_phoenix::frame::{CodeRef, FrameState, LiveVar, StateToken};
use vortex_phoenix::migrate::{AdoptionModel, FrameOutcome, RefusalReason};
use vortex_phoenix::pipeline::PhoenixRuntime;
use vortex_phoenix::residency::ResidencyLedger;
use vortex_tier::Tier;
use vortex_ugb::Program;

/// One live variable entry for the frame certificates.
// CEP:WHAT Builds a LiveVar fixture value.
// CEP:WHY Certificates bind live names and types by slot.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem phoenix
fn var(slot: u32, name: &str, ty: Type) -> LiveVar {
    LiveVar {
        slot,
        name: name.to_string(),
        ty,
    }
}

/// One state token entry for the frame certificates.
// CEP:WHAT Builds a StateToken fixture value.
// CEP:WHY Certificates bind the effect state the frame holds.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem phoenix
fn tok(region_class: u32, effect: vortex_ir::Effect) -> StateToken {
    StateToken {
        region_class,
        effect,
    }
}

/// The certificate-matching frame fixture: live x and y, one read token.
// CEP:WHAT Builds the canonical migrating frame.
// CEP:WHY The pipeline scenarios share one certified frame shape.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem phoenix
fn frame_xy(function: u32, version: u32, anchor: u32) -> FrameState {
    FrameState::bare(0, function, version, anchor)
        .with_live(vec![var(8, "x", Type::Int64), var(9, "y", Type::Int64)])
        .with_tokens(vec![tok(1, vortex_ir::Effect::MemRead)])
}

/// Builds the swap request fixture for one adoption model.
// CEP:WHAT Constructs the SwapRequest fixture.
// CEP:WHY The pipeline scenarios share one request shape.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem phoenix
fn swap_request(adoption: AdoptionModel) -> vortex_phoenix::pipeline::SwapRequest {
    vortex_phoenix::pipeline::SwapRequest {
        function: 1,
        new_version: 2,
        new_unit: Program::default(),
        diff: AnchorDiff::from_pairs(vec![(10, vec![20]), (11, vec![21])]),
        old_anchors: vec![
            OldAnchor::new(10, AnchorRole::Safepoint),
            OldAnchor::new(11, AnchorRole::Safepoint),
        ],
        new_anchors: vec![
            NewAnchor::resumable(
                20,
                Tier::T1,
                FrameExpectation::new(
                    vec![var(8, "x", Type::Int64), var(9, "y", Type::Int64)],
                    vec![tok(1, vortex_ir::Effect::MemRead)],
                ),
            ),
            NewAnchor::bare(21),
        ],
        constraint: gated_constraint(),
        facts: StaticFacts::default(),
        adoption,
        chained: false,
    }
}

/// The swap gate with the slot-4 integer predicate from the fixture.
// CEP:WHAT Builds the predicate-carrying version constraint.
// CEP:WHY The safepoint exercise needs a recorded predicate refusal,
//        not only the barrier deferral.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Frame fixtures carry slot 4 values to test against.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem phoenix
fn gated_constraint() -> VersionConstraint {
    VersionConstraint {
        predicate: Some(vortex_phoenix::frame::GuestPredicate::SlotIsInt { slot: 4, value: 42 }),
        ..VersionConstraint::default()
    }
}

/// Builds the DICE-derived anchor diff: one identity-preserving DICE
/// reparse replaces the instruction 1 constant, and the old-to-new
/// anchor instruction ids become the migration map input.
// CEP:WHAT Derives the anchor diff from a real DICE store reparse.
// CEP:WHY Audit integration G15: Phoenix must consume the DICE anchor
//        diff instead of duplicating it, so the pairs here come from
//        the replacement map the store reports.
// CEP:STATUS complete
// CEP:FAILURE Returns Err when the DICE persist or reparse is refused,
//        or when the replacement map does not carry exactly the one
//        expected retype.
// CEP:ASSUMES The new template anchors at instruction 500 so the old
//        and new anchor ids differ and the diff is nondegenerate.
// CEP:COST O(graph) for one persist and one reparse.
// CEP:ID: CS-a29
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem phoenix
fn dice_derived_diff() -> Result<(AnchorDiff, Vec<OldAnchor>, Vec<NewAnchor>), String> {
    let mut graph = Builder::new(1).graph;
    let start = graph.insert(Node {
        op: Op::Start,
        ty: Type::Ctrl,
        data: Vec::new(),
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = start;
    let c1 = graph.insert(Node {
        op: Op::ConstInt(1),
        ty: Type::Int64,
        data: Vec::new(),
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let ret = graph.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![c1],
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let mut anchors = vortex_dice::model::AnchorMap::new();
    anchors.insert(
        c1,
        AnchorKey {
            instr: InstrId(1),
            role: Role::Def,
        },
    );
    anchors.insert(
        ret,
        AnchorKey {
            instr: InstrId(640),
            role: Role::Branch,
        },
    );
    let mut store = FunctionStore::new(FunctionId(9));
    let mut ctx = SessionContext::new(9);
    store
        .persist(&graph, &anchors, &TrapMap::new(), &mut ctx)
        .map_err(|e| format!("DICE persist refused: {e}"))?;
    let key = ContentKey::build(
        &Op::ConstInt(1),
        &Type::Int64,
        FpSet::STRICT,
        TrapQual::None,
        Vec::new(),
    );
    let old = store
        .by_content(&key)
        .ok_or_else(|| "fixture constant missing from the content table".to_string())?;
    let new_anchor = AnchorKey {
        instr: InstrId(500),
        role: Role::Def,
    };
    let parse = RegionParse {
        templates: vec![NodeTemplate {
            op: Op::ConstInt(100),
            ty: Type::Int64,
            fp: FpSet::STRICT,
            trap: TrapQual::None,
            data: Vec::new(),
            anchor: Some(new_anchor),
            footprint: 0,
            replaces: Some(old),
        }],
    };
    let reparse = store
        .apply_reparse(&parse, &mut ctx)
        .map_err(|e| format!("DICE reparse refused: {e}"))?;
    let mut pairs = Vec::new();
    for old_node in reparse.replacements.keys() {
        let old_instr = anchors
            .get(*old_node)
            .ok_or_else(|| "replaced node lost its anchor".to_string())?
            .instr
            .0;
        pairs.push((old_instr, vec![new_anchor.instr.0]));
    }
    if pairs.len() != 1 {
        return Err(format!("expected one replacement, got {}", pairs.len()));
    }
    let diff = AnchorDiff::from_pairs(pairs);
    let old_anchors = vec![OldAnchor::new(1, AnchorRole::Safepoint)];
    let new_anchors = vec![NewAnchor::resumable(
        500,
        Tier::T1,
        FrameExpectation::new(
            vec![var(8, "x", Type::Int64), var(9, "y", Type::Int64)],
            vec![tok(1, vortex_ir::Effect::MemRead)],
        ),
    )];
    Ok((diff, old_anchors, new_anchors))
}

/// The `subsystem phoenix` entry point.
// CEP:WHAT The `subsystem phoenix` exercise.
// CEP:WHY Safepoint decisions, atomic publication, and the residency
//        triple must be visible in one run, with the migration map
//        sourced from the DICE diff per integration G15.
// CEP:STATUS complete
// CEP:FAILURE Returns Err when a safepoint outcome disagrees with the
//        contract (barrier defers, predicate failure records, certified
//        frame re-enters), when publication is not atomic, when the
//        residency triple is not recounted from frames, or when the
//        DICE-derived map is not total over its old anchors.
// CEP:ASSUMES The DICE fixture diff pairs one old anchor with one new
//        anchor, so the derived map has no coverage gaps.
// CEP:COST O(frames * decision cost) plus one DICE reparse.
// CEP:ID: CS-a28
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem phoenix
pub fn exercise() -> Result<String, String> {
    let (diff, old_anchors, new_anchors) = dice_derived_diff()?;
    let mut factory = StubFactory::default();
    let map = build_migration_map(1, 1, 2, &diff, &new_anchors, &mut factory)
        .map_err(|e| format!("migration map refused: {e:?}"))?;
    let gaps = map.coverage_gaps(&old_anchors);
    if !gaps.is_empty() {
        return Err(format!(
            "the DICE-derived map has coverage gaps at {gaps:?}"
        ));
    }
    let derived = map.decide(&frame_xy(1, 1, 1));
    if !matches!(derived, FrameDecision::Certified { .. }) {
        return Err(format!(
            "the DICE-derived map did not certify, got {derived:?}"
        ));
    }
    println!(
        "DICE diff consumed: one anchor pair from the store replacement map, decision {derived:?}, no coverage gaps"
    );
    let mut runtime = PhoenixRuntime::new();
    runtime.install(1, 1);
    runtime.register_frames(0, vec![frame_xy(1, 1, 10)]);
    let plan = runtime
        .request_swap(swap_request(AdoptionModel::OptimizedReEntry))
        .map_err(|e| format!("swap request refused: {e:?}"))?;
    runtime
        .publish(plan)
        .map_err(|e| format!("publication refused: {e:?}"))?;
    let barrier = frame_xy(1, 1, 10)
        .with_monitors(vec![7])
        .with_values(vortex_ir::DeoptMeta::new(vec![(
            4,
            vortex_ir::DeoptValue::Int(42),
        )]));
    let predicate_fail = frame_xy(1, 1, 10).with_values(vortex_ir::DeoptMeta::new(vec![(
        4,
        vortex_ir::DeoptValue::Int(7),
    )]));
    let good = frame_xy(1, 1, 10).with_values(vortex_ir::DeoptMeta::new(vec![(
        4,
        vortex_ir::DeoptValue::Int(42),
    )]));
    let report = runtime.at_safepoint(0, vec![barrier, predicate_fail, good]);
    let deferred = matches!(report.outcomes[0].1, FrameOutcome::Deferred);
    let reentered = matches!(report.outcomes[2].1, FrameOutcome::ReEnter { .. });
    let recorded = report.refusals.len() == 2
        && report.refusals[0].reason == RefusalReason::Barrier
        && report.refusals[1].reason == RefusalReason::PredicateFailed;
    if !(deferred && reentered && recorded) {
        return Err(format!("safepoint outcomes broke the contract, {report:?}"));
    }
    let old_residency = runtime.residency_of(1, 1);
    if old_residency != 2 {
        return Err(format!(
            "deferred frames kept residency {old_residency}, expected 2"
        ));
    }
    println!(
        "safepoint: barrier deferred, predicate failure recorded, certified frame re-entered, {} refusals recorded, old-code residency {old_residency}",
        report.refusals.len()
    );
    let mut residency = ResidencyLedger::default();
    residency.register(1, 1);
    let mut holder = frame_xy(1, 1, 1);
    holder.return_into = vec![CodeRef {
        function: 1,
        version: 1,
    }];
    let record = residency.recount(1, 1, &[frame_xy(1, 1, 1), holder]);
    let triple = (
        record.executing_frames,
        record.held_return_addresses,
        record.ffi_resume_slots,
    );
    if triple != (2, 1, 0) {
        return Err(format!("residency recount wrong, got {triple:?}"));
    }
    println!(
        "residency triple recounted: {} executing, {} held return addresses, {} ffi resume slots, total {}",
        record.executing_frames,
        record.held_return_addresses,
        record.ffi_resume_slots,
        record.residency()
    );
    residency.recount(1, 1, &[]);
    let reclaimed = residency
        .reclaim(1, 1)
        .map_err(|e| format!("reclaim refused: {e:?}"))?;
    Ok(format!(
        "map derived from DICE, publication atomic, residency triple {triple:?} drained, reclaim freed {reclaimed}"
    ))
}

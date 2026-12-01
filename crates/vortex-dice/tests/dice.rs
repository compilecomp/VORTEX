// CEP:FILE crates/vortex-dice/tests/dice.rs
// CEP:WHAT DICE test suite: design invariants 1 through 7, the negative
//        refusal and regression tests, and the fact-table checks.
// CEP:WHY Every invariant of design 6.10 needs a deterministic test.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE Failing assertions abort the test binary.
// CEP:ASSUMES Test graphs are well formed and children precede producers.
// CEP:COST O(graph) per case over small generated graphs.
// CEP:EVIDENCE cargo test -p vortex-dice

#![allow(clippy::expect_used, clippy::unwrap_used)]

//! DICE invariant and negative test suite.

use std::collections::{BTreeSet, HashMap};

use vortex_ir::{Effect, EffectSet, FpSet, Graph, Node, NodeId, Op, Type};

use vortex_dice::delta::{compute_node_delta, IdTable, UnitDiff};
use vortex_dice::depgraph::{
    versioned_inputs, DepGraph, EvalFn, EvalOutput, Instrumentation, QueryEval, QueryKind,
    QueryRegistry,
};
use vortex_dice::differential::run_differential;
use vortex_dice::gate::{CompilationRequestExt, CompileRoute, N_MIN_NODES};
use vortex_dice::gvn_inc::GvnClassTable;
use vortex_dice::licm_inc::LicmFactTable;
use vortex_dice::model::{
    AliasFacts, AnchorKey, AnchorMap, DiceError, FunctionId, InstrId, LoopId, LoopRecord,
    LoopTable, Role, SessionContext, TrapMap, TrapQual,
};
use vortex_dice::store::FunctionStore;
use vortex_dice::version::{GraphVersion, NodeTemplate, PinReason, RegionParse};
use vortex_dice::DiceSession;

/// Builds the standard six-node chain: Start, two constants, an add, a
/// Load, and a Return.
// CEP:WHAT Constructs the shared small test graph.
// CEP:WHY Most invariant tests mutate one constant of this shape.
// CEP:STATUS complete
// CEP:FAILURE Panics on builder misuse.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dice
fn chain_graph(first: u64) -> (Graph, AnchorMap) {
    let mut graph = Graph::new(1);
    let mut anchors = AnchorMap::new();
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
    let c1 = graph.insert(Node {
        op: Op::ConstInt(first as i64),
        ty: Type::Int64,
        data: Vec::new(),
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let c2 = graph.insert(Node {
        op: Op::ConstInt(2),
        ty: Type::Int64,
        data: Vec::new(),
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let add = graph.insert(Node {
        op: Op::IAdd,
        ty: Type::Int64,
        data: vec![c1, c2],
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let load = graph.insert(Node {
        op: Op::Load,
        ty: Type::Int64,
        data: vec![add],
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::of(Effect::MemRead),
        fp: FpSet::STRICT,
        footprint: 1,
    });
    let ret = graph.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![add],
        ctrl: vec![start],
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    for (nid, instr, role) in [
        (c1, 1u32, Role::Def),
        (c2, 2, Role::Def),
        (add, 3, Role::Def),
        (load, 4, Role::CallSite),
        (ret, 5, Role::Branch),
    ] {
        anchors.insert(
            nid,
            AnchorKey {
                instr: InstrId(instr),
                role,
            },
        );
    }
    (graph, anchors)
}

/// Persists the standard chain into a fresh store.
// CEP:WHAT Persists the chain fixture.
// CEP:WHY Tests start from one shared persisted state.
// CEP:STATUS complete
// CEP:FAILURE Panics on persist refusal.
// CEP:ASSUMES Anchors cover every non-entry node.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-dice
fn chain_store(first: u64) -> (FunctionStore, SessionContext, GraphVersion) {
    let (graph, anchors) = chain_graph(first);
    let mut store = FunctionStore::new(FunctionId(1));
    let mut ctx = SessionContext::new(9);
    let out = store
        .persist(&graph, &anchors, &TrapMap::new(), &mut ctx)
        .unwrap();
    (store, ctx, out.version)
}

/// The region re-parse replacing the first constant.
// CEP:WHAT Builds the retype re-parse for the fixture.
// CEP:WHY The delta tests retype the instruction anchored at id 1.
// CEP:STATUS complete
// CEP:FAILURE Panics when the constant is not interned.
// CEP:ASSUMES The store persisted the chain fixture.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dice
fn retype_parse(store: &FunctionStore) -> RegionParse {
    let key = vortex_dice::model::ContentKey::build(
        &Op::ConstInt(1),
        &Type::Int64,
        FpSet::STRICT,
        TrapQual::None,
        Vec::new(),
    );
    let old = store.by_content(&key).unwrap();
    RegionParse {
        templates: vec![NodeTemplate {
            op: Op::ConstInt(100),
            ty: Type::Int64,
            fp: FpSet::STRICT,
            trap: TrapQual::None,
            data: Vec::new(),
            anchor: Some(AnchorKey {
                instr: InstrId(1),
                role: Role::Def,
            }),
            footprint: 0,
            replaces: Some(old),
        }],
    }
}

/// The retype unit diff for the fixture.
// CEP:WHAT Builds the retype unit diff.
// CEP:WHY Delta tests align on the instruction id of the first constant.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dice
fn retype_diff() -> UnitDiff {
    UnitDiff::IdPreserving {
        retired: Vec::new(),
        fresh: Vec::new(),
        retyped: vec![InstrId(1)],
    }
}

/// An eval closure that tracked-reads one node.
// CEP:WHAT Builds a node-reading query closure.
// CEP:WHY Red-green tests need queries with controlled read sets.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dice
fn read_node_eval(id: NodeId, cost: u64) -> EvalFn {
    Box::new(move |e: &mut QueryEval<'_>| {
        let value = e
            .read_node(id)
            .map(|n| u64::from(vortex_dice::model::opcode_key(&n.op).0))
            .unwrap_or(0);
        EvalOutput { value, cost }
    })
}

/// Invariant 1: the differential harness proves incremental equals full
/// recompute over the generated scenario set.
// CEP:WHAT Runs the differential harness end to end.
// CEP:WHY Design 6.10 item 1 is the acceptance mechanism.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Scenarios are deterministic from the seed.
// CEP:COST O(scenarios x |G|^2).
// CEP:EVIDENCE cargo test -p vortex-dice
// CEP:ID: DICE-a42
#[test]
fn inv1_differential_equivalence() {
    let report = run_differential(24, 2026);
    assert!(
        report.is_equivalent(),
        "differential mismatches: {:?}",
        report.mismatches
    );
}

/// Invariant 2, positive: tracked queries with unchanged inputs stay green
/// through the session evaluator while the touched query re-evaluates.
// CEP:WHAT Runs a session-level red-green evaluation.
// CEP:WHY Green reuse requires tracked reads over unchanged inputs only.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES The wide graph clears the break-even gate.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-dice
// CEP:ID: DICE-a43
#[test]
fn inv2_tracked_read_reuse_green() {
    let mut session =
        DiceSession::new(1, vec!["gvn_pass", "licm_pass"], Instrumentation::Poisoning);
    session.register_pass("gvn_pass", vec![QueryKind::GvnClass]);
    session.register_pass("licm_pass", vec![QueryKind::LicmFacts]);
    let mut graph = Graph::new(1);
    let mut anchors = AnchorMap::new();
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
    let c2 = graph.insert(Node {
        op: Op::ConstInt(2),
        ty: Type::Int64,
        data: Vec::new(),
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let add = graph.insert(Node {
        op: Op::IAdd,
        ty: Type::Int64,
        data: vec![c1, c2],
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    for i in 0..N_MIN_NODES + 8 {
        let nid = graph.insert(Node {
            op: Op::ConstInt(10 + i as i64),
            ty: Type::Int64,
            data: Vec::new(),
            ctrl: Vec::new(),
            state: Vec::new(),
            except: Vec::new(),
            effects: EffectSet::PURE,
            fp: FpSet::STRICT,
            footprint: 0,
        });
        anchors.insert(
            nid,
            AnchorKey {
                instr: InstrId(100 + i as u32),
                role: Role::Def,
            },
        );
    }
    let ret = graph.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![add],
        ctrl: vec![start],
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    anchors.insert(
        c1,
        AnchorKey {
            instr: InstrId(1),
            role: Role::Def,
        },
    );
    anchors.insert(
        c2,
        AnchorKey {
            instr: InstrId(2),
            role: Role::Def,
        },
    );
    anchors.insert(
        add,
        AnchorKey {
            instr: InstrId(3),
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
    let fid = FunctionId(1);
    session
        .persist_function(fid, &graph, &anchors, &TrapMap::new())
        .unwrap();
    let store = session.store(fid).unwrap();
    let key = vortex_dice::model::ContentKey::build(
        &Op::ConstInt(1),
        &Type::Int64,
        FpSet::STRICT,
        TrapQual::None,
        Vec::new(),
    );
    let old = store.by_content(&key).unwrap();
    let q_touched = session
        .attach_query(fid, QueryKind::GvnClass, read_node_eval(old, 1))
        .unwrap();
    let q_alias = session
        .attach_query(
            fid,
            QueryKind::AliasSnapshot,
            Box::new(|e: &mut QueryEval<'_>| {
                let value = e.read_alias_epoch();
                EvalOutput { value, cost: 1 }
            }),
        )
        .unwrap();
    session.run_full(fid).unwrap();
    let parse = RegionParse {
        templates: vec![NodeTemplate {
            op: Op::ConstInt(100),
            ty: Type::Int64,
            fp: FpSet::STRICT,
            trap: TrapQual::None,
            data: Vec::new(),
            anchor: Some(AnchorKey {
                instr: InstrId(1),
                role: Role::Def,
            }),
            footprint: 0,
            replaces: Some(old),
        }],
    };
    let report = session
        .apply_redefinition(fid, &retype_diff(), &parse, false)
        .unwrap();
    assert_eq!(report.route, CompileRoute::Incremental);
    let eval = report.eval.unwrap();
    assert_eq!(eval.red_evaluated, 1);
    assert!(eval.green_reused >= 1);
    assert!(eval.cap_held);
    let results = session.results(fid).unwrap();
    assert!(results.contains_key(&q_touched));
    assert!(results.contains_key(&q_alias));
}

/// Invariant 2, negative: an untracked raw read in a poisoning build fails
/// loudly with PoisonedRead instead of reusing silently.
// CEP:WHAT Asserts the poisoning detector.
// CEP:WHY Read poisoning converts invariant 2 violations into failures.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Instrumentation::Poisoning is active.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-dice
// CEP:ID: DICE-a44
#[test]
fn inv2_poisoned_read_negative() {
    let (store, _ctx, _v) = chain_store(1);
    let mut dg = DepGraph::default();
    dg.register_query(
        FunctionId(1),
        QueryKind::GvnClass,
        Box::new(|e: &mut QueryEval<'_>| {
            let _ = e.raw_node(NodeId(1));
            EvalOutput { value: 0, cost: 1 }
        }),
    );
    let loops = LoopTable::default();
    let aliases = AliasFacts::default();
    let inputs = versioned_inputs(&store, &loops);
    let err = dg
        .run_full(
            &store,
            &inputs,
            &aliases,
            &loops,
            Instrumentation::Poisoning,
        )
        .unwrap_err();
    assert!(matches!(err, DiceError::PoisonedRead));
    let mut dg_ok = DepGraph::default();
    dg_ok.register_query(
        FunctionId(1),
        QueryKind::GvnClass,
        read_node_eval(NodeId(1), 1),
    );
    dg_ok
        .run_full(&store, &inputs, &aliases, &loops, Instrumentation::Release)
        .unwrap();
}

/// Invariant 3: persistent version storage stays within 2.5x the flat
/// graph across several incremental updates.
// CEP:WHAT Asserts the sharing bound after updates.
// CEP:WHY Goal 5 bounds version overhead per function.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(graph x versions).
// CEP:EVIDENCE cargo test -p vortex-dice
// CEP:ID: DICE-a45
#[test]
fn inv3_sharing_bound() {
    let (mut store, mut ctx, mut current) = chain_store(1);
    for i in 0..4 {
        let parse = RegionParse {
            templates: vec![NodeTemplate {
                op: Op::ConstInt(1000 + i),
                ty: Type::Int64,
                fp: FpSet::STRICT,
                trap: TrapQual::None,
                data: Vec::new(),
                anchor: Some(AnchorKey {
                    instr: InstrId((100 + i) as u32),
                    role: Role::Def,
                }),
                footprint: 0,
                replaces: None,
            }],
        };
        let reparse = store.apply_reparse(&parse, &mut ctx).unwrap();
        store
            .respine(&HashMap::new(), &BTreeSet::new(), &mut ctx)
            .unwrap();
        let materialized: BTreeSet<NodeId> = reparse.added.iter().copied().collect();
        current = store.commit_version(Some(current), Vec::new(), materialized, BTreeSet::new());
        store.validate(current).unwrap();
    }
    assert!(store.within_sharing_bound());
    assert!(store.persisted_count() <= 5 * store.arena_len() / 2 + 1);
}

/// Invariant 4: pinned versions survive pruning and a version with live
/// readers refuses the prune with PruneBlocked.
// CEP:WHAT Asserts the pinning discipline positives and negative.
// CEP:WHY Design 6.3: a pruned version has no live reader.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(versions).
// CEP:EVIDENCE cargo test -p vortex-dice
// CEP:ID: DICE-a46
#[test]
fn inv4_pinning_and_prune_blocked() {
    let (mut store, _ctx, v1) = chain_store(1);
    store.pin(v1, PinReason::AegisProofLedger).unwrap();
    let v2 = store.commit_version(Some(v1), Vec::new(), BTreeSet::new(), BTreeSet::new());
    let _v3 = store.commit_version(Some(v2), Vec::new(), BTreeSet::new(), BTreeSet::new());
    store.open_reader(v2).unwrap();
    let err = store.prune(0).unwrap_err();
    assert!(matches!(err, DiceError::PruneBlocked { .. }));
    store.close_reader(v2).unwrap();
    let pruned = store.prune(0).unwrap();
    assert!(!pruned.contains(&v1), "pinned version was pruned");
    assert!(pruned.contains(&v2));
    assert!(!pruned.contains(&v1));
    assert!(matches!(store.record(v1), Ok(rec) if rec.pins.contains(&PinReason::AegisProofLedger)));
}

/// Invariant 5: legacy unit diffs are total kills, and a live consumer of
/// a killed node without a replacement is a ParseMismatch, never a guess.
// CEP:WHAT Asserts delta totality positives and negative.
// CEP:WHY Kills may only cost reuse, never correctness.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-dice
// CEP:ID: DICE-a47
#[test]
fn inv5_delta_totality_and_mismatch() {
    let legacy = IdTable::legacy();
    let id_table = IdTable::new();
    let diff = UnitDiff::compute(&legacy, &id_table);
    assert_eq!(diff, UnitDiff::LegacyNoIdTable);
    let (mut store, mut ctx, _v) = chain_store(1);
    let delta = compute_node_delta(&store, &diff, false);
    assert!(delta.total_kill);
    let mut session = DiceSession::new(2, vec!["p"], Instrumentation::Release);
    session.register_pass("p", vec![QueryKind::GvnClass]);
    let (graph, anchors) = chain_graph(1);
    session
        .persist_function(FunctionId(1), &graph, &anchors, &TrapMap::new())
        .unwrap();
    let report = session
        .apply_redefinition(
            FunctionId(1),
            &UnitDiff::LegacyNoIdTable,
            &RegionParse::default(),
            false,
        )
        .unwrap();
    assert_eq!(report.route, CompileRoute::FullRecompile);
    let killed_only: HashMap<NodeId, NodeId> = HashMap::new();
    let err = store
        .respine(&killed_only, &BTreeSet::from([NodeId(1)]), &mut ctx)
        .unwrap_err();
    assert!(matches!(err, DiceError::ParseMismatch { .. }));
    let request = CompilationRequestExt::at_event_time(None, 3, 6);
    assert_eq!(
        request.delta_estimate.unwrap().route,
        CompileRoute::FullRecompile
    );
}

/// Invariant 6: when red evaluation exceeds twice the full baseline the
/// evaluator abandons incremental mode and reports FullRecompile.
// CEP:WHAT Asserts the overhead cap fallback.
// CEP:WHY The cap is the dynamic backstop of design 6.2.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Eval costs vary with the alias epoch in this model.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-dice
// CEP:ID: DICE-a48
#[test]
fn inv6_overhead_cap() {
    let (store, _ctx, _v) = chain_store(1);
    let mut dg = DepGraph::default();
    for _ in 0..10 {
        dg.register_query(
            FunctionId(1),
            QueryKind::AliasSnapshot,
            Box::new(|e: &mut QueryEval<'_>| {
                let epoch = e.read_alias_epoch();
                let cost = if epoch == 0 { 1 } else { 1000 };
                EvalOutput { value: epoch, cost }
            }),
        );
    }
    let loops = LoopTable::default();
    let aliases = AliasFacts::default();
    let inputs = versioned_inputs(&store, &loops);
    dg.run_full(
        &store,
        &inputs,
        &aliases,
        &loops,
        Instrumentation::Poisoning,
    )
    .unwrap();
    let mut bumped_store = {
        let mut s = FunctionStore::new(FunctionId(1));
        let (graph, anchors) = chain_graph(1);
        let mut ctx = SessionContext::new(9);
        s.persist(&graph, &anchors, &TrapMap::new(), &mut ctx)
            .unwrap();
        s.alias_epoch += 1;
        s
    };
    let delta = compute_node_delta(&bumped_store, &retype_diff(), false);
    let inputs_after = versioned_inputs(&bumped_store, &loops);
    let audit = QueryRegistry::default().audit_totality(&["gvn_pass"]);
    let outcome = dg
        .reopt(
            &delta,
            &bumped_store,
            &inputs_after,
            &aliases,
            &loops,
            &audit,
            Instrumentation::Poisoning,
        )
        .unwrap();
    assert!(!outcome.cap_held, "cap should be violated");
    assert_eq!(outcome.route, CompileRoute::FullRecompile);
    assert_eq!(outcome.red_evaluated, 10);
    let _ = &mut bumped_store;
}

/// Invariant 7: identical inputs persist to identical node ids and
/// outcomes across independent sessions.
// CEP:WHAT Asserts session-relative determinism.
// CEP:WHY Compiler-pool interleaving must not change any function's ids.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Same session id and inputs on both runs.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-dice
// CEP:ID: DICE-a49
#[test]
fn inv7_session_determinism() {
    let (graph, anchors) = chain_graph(1);
    let mut a = FunctionStore::new(FunctionId(1));
    let mut ca = SessionContext::new(77);
    let out_a = a
        .persist(&graph, &anchors, &TrapMap::new(), &mut ca)
        .unwrap();
    let mut b = FunctionStore::new(FunctionId(1));
    let mut cb = SessionContext::new(77);
    let out_b = b
        .persist(&graph, &anchors, &TrapMap::new(), &mut cb)
        .unwrap();
    assert_eq!(out_a, out_b);
    assert_eq!(
        a.visible_nodes(out_a.version).unwrap(),
        b.visible_nodes(out_b.version).unwrap()
    );
    assert_eq!(a.arena_len(), b.arena_len());
}

/// Regression (persist fixes a and b): an unanchored identity node is
/// refused with UnanchoredIdentity instead of panicking, and a persisted
/// version is sealed by validation before persist returns.
// CEP:WHAT Asserts the persist refusal and validation fixes.
// CEP:WHY Persist must never panic on Start or unanchored nodes, and only
//        validated versions serve later compilations.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-dice
// CEP:ID: DICE-a50
#[test]
fn persist_validation_and_unanchored_refusal() {
    let (graph, anchors) = chain_graph(1);
    let mut store = FunctionStore::new(FunctionId(1));
    let mut ctx = SessionContext::new(5);
    let out = store
        .persist(&graph, &anchors, &TrapMap::new(), &mut ctx)
        .unwrap();
    assert!(store.record(out.version).unwrap().validated);
    let bare = AnchorMap::new();
    let (no_anchor_graph, _) = chain_graph(3);
    let mut store2 = FunctionStore::new(FunctionId(2));
    let mut ctx2 = SessionContext::new(5);
    let err = store2
        .persist(&no_anchor_graph, &bare, &TrapMap::new(), &mut ctx2)
        .unwrap_err();
    assert!(matches!(err, DiceError::UnanchoredIdentity { .. }));
    assert_eq!(err.to_string(), "identity node 1 has no anchor");
}

/// Regression (re-spine fix c): an identity node that maps to itself has
/// its stale data edges refreshed to the replacement.
// CEP:WHAT Asserts the self-map data refresh.
// CEP:WHY intern_identity returns the existing node, so without the
//        refresh the Load would keep its input into the replaced node.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES The Load and Return consume the re-spined add.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-dice
// CEP:ID: DICE-a51
#[test]
fn respine_identity_self_map_refresh() {
    let (mut store, mut ctx, _v) = chain_store(1);
    let parse = retype_parse(&store);
    let reparse = store.apply_reparse(&parse, &mut ctx).unwrap();
    let delta = compute_node_delta(&store, &retype_diff(), false);
    let respine = store
        .respine(&reparse.replacements, &delta.killed, &mut ctx)
        .unwrap();
    let new_const = reparse.replacements.values().copied().next().unwrap();
    let load_set = store.nodes_for_instr(InstrId(4));
    let load = load_set.into_iter().next().unwrap();
    let new_add = respine.remap.get(&NodeId(3)).copied().unwrap();
    assert_eq!(
        store.node(new_add).unwrap().data,
        vec![new_const, NodeId(2)]
    );
    assert_eq!(store.node(load).unwrap().data, vec![new_add]);
    assert!(store.consumers_of(new_add).contains(&load));
    assert!(respine.remap.contains_key(&NodeId(3)) || store.node(NodeId(3)).is_some());
}

/// Registry totality, incremental GVN re-validation, and loop-scoped LICM
/// fact re-derivation over the LoopTable epochs.
// CEP:WHAT Asserts the registry audit and the fact tables.
// CEP:WHY Design 6.5 registry totality and 6.6/6.7 restricted
//        re-derivation need direct checks.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Loop membership is single-valued.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-dice
// CEP:ID: DICE-a52
#[test]
fn registry_licm_gvn_fact_derivation() {
    let mut registry = QueryRegistry::default();
    registry.register_pass("gvn_pass", vec![QueryKind::GvnClass]);
    assert!(matches!(
        registry.audit_totality(&["gvn_pass", "licm_pass"]),
        vortex_dice::depgraph::RegistryAudit::ForcedRed { pass: "licm_pass" }
    ));
    registry.register_pass("licm_pass", vec![QueryKind::LicmFacts]);
    assert!(matches!(
        registry.audit_totality(&["gvn_pass", "licm_pass"]),
        vortex_dice::depgraph::RegistryAudit::Total
    ));

    let (mut store, _ctx, _v) = chain_store(1);
    let table = GvnClassTable::derive_full(&store);
    let users = BTreeSet::from([NodeId(3)]);
    let reval = table.clone().revalidate_users(&store, &users);
    assert_eq!(reval.revalidated, 1);
    assert!(reval.changed_class.is_empty());

    let mut loops = LoopTable::default();
    loops.loops.insert(
        LoopId(0),
        LoopRecord {
            header: NodeId(3),
            members: BTreeSet::from([NodeId(1), NodeId(3)]),
            exits: BTreeSet::from([NodeId(3)]),
            preheader: None,
        },
    );
    loops.epoch = 1;
    store.loop_body_epochs.insert(LoopId(0), 4);
    let aliases = AliasFacts::default();
    let mut facts = LicmFactTable::default();
    let summary = facts
        .rederive_loop(&store, &loops, &aliases, LoopId(0))
        .unwrap();
    assert_eq!(summary.examined, 2);
    let fact = facts.fact(LoopId(0), NodeId(1)).unwrap();
    assert!(fact.invariant);
    store.loop_body_epochs.insert(LoopId(0), 5);
    let undone = facts.sweep_red_loops(&store, &BTreeSet::new());
    assert_eq!(undone, 2);
    assert_eq!(facts.len(), 0);
    assert!(facts.fact(LoopId(0), NodeId(1)).is_none());
    let summary = facts
        .rederive_loop(&store, &loops, &aliases, LoopId(0))
        .unwrap();
    assert!(summary.hoistable >= 1);
}

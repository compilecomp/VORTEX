// CEP:FILE crates/vortex-cli/src/subsystems/dice.rs
// CEP:WHAT The DICE exercise: persist a session graph, apply one
//        identity-preserving redefinition, and prove incremental
//        re-optimization against tracked queries.
// CEP:WHY Operators need one command that shows the DICE invariant 2
//        contract end to end on the real public API, adapted from
//        crates/vortex-dice/tests/dice.rs.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE Every API refusal maps to a typed Err string; the route
//        and the evaluator counters are re-checked before reporting.
// CEP:ASSUMES The fixture graph clears the N_MIN_NODES break-even gate
//        so the incremental route is the honest expectation.
// CEP:COST O(graph) for persist and one incremental redefinition.
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem dice
//! The `vortex subsystem dice` exercise.

use vortex_dice::delta::UnitDiff;
use vortex_dice::depgraph::{EvalFn, EvalOutput, Instrumentation, QueryEval, QueryKind};
use vortex_dice::gate::{CompileRoute, N_MIN_NODES};
use vortex_dice::model::{
    AnchorKey, AnchorMap, ContentKey, FunctionId, InstrId, Role, TrapMap, TrapQual,
};
use vortex_dice::version::{NodeTemplate, RegionParse};
use vortex_dice::DiceSession;
use vortex_ir::{Effect, EffectSet, FpSet, Graph, Node, NodeId, Op, Type};

/// Builds one plain ET-SoN node for the fixture graph.
// CEP:WHAT Constructs a node with the shared strict footprint.
// CEP:WHY The fixture needs uniform node shapes without repetition.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem dice
fn graph_node(op: Op, ty: Type, data: Vec<NodeId>, reads: bool) -> Node {
    Node {
        op,
        ty,
        data,
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: if reads {
            EffectSet::of(Effect::MemRead)
        } else {
            EffectSet::PURE
        },
        fp: FpSet::STRICT,
        footprint: u64::from(reads),
    }
}

/// Builds the persisted fixture: constants, an add, a wide filler body
/// that clears the incremental break-even gate, and a return.
// CEP:WHAT Constructs the anchored fixture graph.
// CEP:WHY DICE refuses unanchored identity nodes, so every non-entry
//        node carries an anchor and the filler crosses N_MIN_NODES.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail, the builder only mints fresh nodes.
// CEP:ASSUMES Anchor instruction ids are unique in the fixture.
// CEP:COST O(N_MIN_NODES).
// CEP:ID: CS-a20
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem dice
fn chain_graph() -> (Graph, AnchorMap) {
    let mut graph = Graph::new(1);
    let mut anchors = AnchorMap::new();
    let start = graph.insert(graph_node(Op::Start, Type::Ctrl, Vec::new(), false));
    let c1 = graph.insert(graph_node(Op::ConstInt(1), Type::Int64, Vec::new(), false));
    let c2 = graph.insert(graph_node(Op::ConstInt(2), Type::Int64, Vec::new(), false));
    let add = graph.insert(graph_node(Op::IAdd, Type::Int64, vec![c1, c2], false));
    for i in 0..N_MIN_NODES + 8 {
        let filler = graph.insert(graph_node(
            Op::ConstInt(10 + i as i64),
            Type::Int64,
            Vec::new(),
            false,
        ));
        anchors.insert(
            filler,
            AnchorKey {
                instr: InstrId(100 + i as u32),
                role: Role::Def,
            },
        );
    }
    let ret = graph.insert(graph_node(Op::Return, Type::Ctrl, vec![add], false));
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
    let _ = start;
    (graph, anchors)
}

/// Builds the tracked-read query closure used for the touched GVN query.
// CEP:WHAT Wraps one node read into an eval closure.
// CEP:WHY Green reuse needs tracked reads with a controlled read set.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail, an absent node reads as zero.
// CEP:ASSUMES None.
// CEP:COST O(1) per evaluation.
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem dice
fn read_node_eval(id: NodeId, cost: u64) -> EvalFn {
    Box::new(move |e: &mut QueryEval<'_>| {
        let value = e
            .read_node(id)
            .map(|n| u64::from(vortex_dice::model::opcode_key(&n.op).0))
            .unwrap_or(0);
        EvalOutput { value, cost }
    })
}

/// Builds the retype re-parse replacing the instruction 1 constant.
// CEP:WHAT Constructs the RegionParse for the redefinition.
// CEP:WHY The retype is identity preserving, so the delta keeps the
//        anchor and replaces the interned constant in place.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail, the template references minted ids.
// CEP:ASSUMES `old` is the node currently carrying ConstInt(1).
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem dice
fn retype_parse(old: NodeId) -> RegionParse {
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

/// Runs the DICE exercise: persist, attach tracked queries, full pass,
/// redefinition, and the incremental versus full route decision.
// CEP:WHAT The `subsystem dice` entry point.
// CEP:WHY The invariant 2 flow (persist, evaluate, redefine, re-evaluate
//        incrementally) must run outside the test suite too.
// CEP:STATUS complete
// CEP:FAILURE Returns Err with the typed refusal text when persist, the
//        queries, the full pass, or the redefinition is refused, and
//        re-checks the route, the cap, and the query results before
//        reporting success.
// CEP:ASSUMES The fixture clears the break-even gate, so Incremental is
//        the only honest route and any other route is a failure.
// CEP:COST O(graph) persist plus one bounded incremental evaluation.
// CEP:ID: CS-a21
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem dice
pub fn exercise() -> Result<String, String> {
    let mut session =
        DiceSession::new(1, vec!["gvn_pass", "licm_pass"], Instrumentation::Poisoning);
    session.register_pass("gvn_pass", vec![QueryKind::GvnClass]);
    session.register_pass("licm_pass", vec![QueryKind::LicmFacts]);
    let fid = FunctionId(1);
    let (graph, anchors) = chain_graph();
    session
        .persist_function(fid, &graph, &anchors, &TrapMap::new())
        .map_err(|e| format!("persist refused: {e}"))?;
    let store = session
        .store(fid)
        .ok_or_else(|| "persisted function missing from the session".to_string())?;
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
    let nodes = (store.arena_len(), store.persisted_count());
    let q_gvn = session
        .attach_query(fid, QueryKind::GvnClass, read_node_eval(old, 1))
        .map_err(|e| format!("gvn query refused: {e}"))?;
    let q_alias = session
        .attach_query(
            fid,
            QueryKind::AliasSnapshot,
            Box::new(|e: &mut QueryEval<'_>| {
                let value = e.read_alias_epoch();
                EvalOutput { value, cost: 1 }
            }),
        )
        .map_err(|e| format!("alias query refused: {e}"))?;
    session
        .run_full(fid)
        .map_err(|e| format!("full evaluation refused: {e}"))?;
    let diff = UnitDiff::IdPreserving {
        retired: Vec::new(),
        fresh: Vec::new(),
        retyped: vec![InstrId(1)],
    };
    let report = session
        .apply_redefinition(fid, &diff, &retype_parse(old), false)
        .map_err(|e| format!("redefinition refused: {e}"))?;
    if report.route != CompileRoute::Incremental {
        return Err(format!(
            "expected the incremental route, got {:?}",
            report.route
        ));
    }
    let eval = report
        .eval
        .ok_or_else(|| "incremental report carried no evaluator summary".to_string())?;
    if !eval.cap_held {
        return Err("incremental run exceeded the overhead cap".to_string());
    }
    let results = session
        .results(fid)
        .ok_or_else(|| "result lookup refused".to_string())?;
    if !(results.contains_key(&q_gvn) && results.contains_key(&q_alias)) {
        return Err("re-evaluation lost a tracked query result".to_string());
    }
    println!(
        "persist: {} arena nodes, {} persisted versions, {} anchored fixture nodes",
        nodes.0,
        nodes.1,
        anchors.len()
    );
    println!(
        "redefinition: const 1 -> 100 at instruction 1, route {:?}, {} red evaluated, {} green reused",
        report.route, eval.red_evaluated, eval.green_reused
    );
    Ok(format!(
        "incremental reopt held the cap, {} red / {} green reused, {} queries served",
        eval.red_evaluated,
        eval.green_reused,
        results.len()
    ))
}

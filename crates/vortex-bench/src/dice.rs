// CEP:FILE crates/vortex-bench/src/dice.rs
// CEP:WHAT DICE bench: full session recompute versus incremental reopt
//        after one small redefinition over a wide persistent graph; the
//        incremental-over-full ratio is the harness headline number.
// CEP:WHY DICE's reason to exist is that a small change costs a small
//        recompile; the ratio measured here is the direct test of that
//        claim on real session machinery.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A persist, query, evaluation, or redefinition error panics
//        and the harness records a skip row; the gate route is reported
//        in the row note either way.
// CEP:ASSUMES The wide graph clears the break-even gate and the retype
//        diff is the verified id-preserving protocol product.
// CEP:COST O(|G|) per full recompute, O(|B| + red queries) per reopt.
// CEP:EVIDENCE cargo run -q -p vortex-bench

//! DICE bench module.

use crate::{measure_setup, Row};
use vortex_dice::delta::UnitDiff;
use vortex_dice::depgraph::{EvalFn, EvalOutput, Instrumentation, QueryEval, QueryKind};
use vortex_dice::gate::N_MIN_NODES;
use vortex_dice::model::{
    AnchorKey, AnchorMap, ContentKey, FunctionId, InstrId, Role, TrapMap, TrapQual,
};
use vortex_dice::version::{NodeTemplate, RegionParse};
use vortex_dice::DiceSession;
use vortex_ir::{EffectSet, FpSet, Graph, Node, NodeId, Op, Type};

/// Filler constants widening the graph past the break-even gate.
const FILLERS: usize = N_MIN_NODES + 8;
/// Session function id used by both benches.
const FID: FunctionId = FunctionId(1);

/// Builds the wide persistent function graph.
// CEP:WHAT Constructs Start, two constants, an add, filler constants
//        with anchors, and a Return; `first` retypes the first constant.
// CEP:WHY The same shape with `first` in {1, 100} is the before and
//        after graph of the redefinition event.
// CEP:STATUS complete
// CEP:FAILURE Panics on builder misuse.
// CEP:ASSUMES None.
// CEP:COST O(FILLERS).
// CEP:EVIDENCE cargo run -q -p vortex-bench
// CEP:ID: BENCH-a07
fn bench_graph(first: i64) -> (Graph, AnchorMap) {
    let mut graph = Graph::new(1);
    let mut anchors = AnchorMap::new();
    let start = graph.insert(Node {
        op: Op::Start,
        ty: Type::Ctrl,
        data: vec![],
        ctrl: vec![],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let c1 = graph.insert(Node {
        op: Op::ConstInt(first),
        ty: Type::Int64,
        data: vec![],
        ctrl: vec![],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let c2 = graph.insert(Node {
        op: Op::ConstInt(2),
        ty: Type::Int64,
        data: vec![],
        ctrl: vec![],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let add = graph.insert(Node {
        op: Op::IAdd,
        ty: Type::Int64,
        data: vec![c1, c2],
        ctrl: vec![],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    for i in 0..FILLERS {
        let nid = graph.insert(Node {
            op: Op::ConstInt(10 + i as i64),
            ty: Type::Int64,
            data: vec![],
            ctrl: vec![],
            state: vec![],
            except: vec![],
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
        state: vec![],
        except: vec![],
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
    (graph, anchors)
}

/// Builds a query closure that tracked-reads one node.
// CEP:WHAT Wraps the node-reading EvalFn construction.
// CEP:WHY The red-green evaluator needs tracked reads with a bounded
//        cost model, exactly as the session tests attach them.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -q -p vortex-bench
fn read_node_eval(id: NodeId, cost: u64) -> EvalFn {
    Box::new(move |e: &mut QueryEval<'_>| {
        let value = e
            .read_node(id)
            .map(|n| u64::from(vortex_dice::model::opcode_key(&n.op).0))
            .unwrap_or(0);
        EvalOutput { value, cost }
    })
}

/// Opens a session on the graph, attaches the two tracked queries, and
/// runs the full evaluation.
// CEP:WHAT Prepares the incremental bench's untimed baseline state.
// CEP:WHY The reopt event must be timed on a session whose full
//        baseline already exists, mirroring the steady-state compiler.
// CEP:STATUS complete
// CEP:FAILURE Panics on persist, attach, or evaluation failure.
// CEP:ASSUMES The graph clears the break-even gate.
// CEP:COST O(FILLERS).
// CEP:EVIDENCE cargo run -q -p vortex-bench
// CEP:ID: BENCH-a08
fn prepared_session(first: i64) -> (DiceSession, NodeId) {
    let mut session =
        DiceSession::new(7, vec!["gvn_pass", "licm_pass"], Instrumentation::Poisoning);
    session.register_pass("gvn_pass", vec![QueryKind::GvnClass]);
    session.register_pass("licm_pass", vec![QueryKind::LicmFacts]);
    let (graph, anchors) = bench_graph(first);
    session
        .persist_function(FID, &graph, &anchors, &TrapMap::new())
        .expect("persist");
    let key = ContentKey::build(
        &Op::ConstInt(1),
        &Type::Int64,
        FpSet::STRICT,
        TrapQual::None,
        Vec::new(),
    );
    let old = {
        let store = session.store(FID).expect("store");
        store.by_content(&key).expect("interned constant")
    };
    session
        .attach_query(FID, QueryKind::GvnClass, read_node_eval(old, 1))
        .expect("attach");
    session
        .attach_query(
            FID,
            QueryKind::AliasSnapshot,
            Box::new(|e: &mut QueryEval<'_>| {
                let value = e.read_alias_epoch();
                EvalOutput { value, cost: 1 }
            }),
        )
        .expect("attach");
    session.run_full(FID).expect("full run");
    (session, old)
}

/// Builds the region parse that retypes the anchored constant.
// CEP:WHAT Wraps the NodeTemplate construction.
// CEP:WHY The redefinition protocol needs the re-parsed region and the
//        interned node it replaces.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -q -p vortex-bench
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

/// The verified id-preserving retype diff.
// CEP:WHAT Wraps the UnitDiff construction.
// CEP:WHY The event retypes one instruction and retires none.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -q -p vortex-bench
fn retype_diff() -> UnitDiff {
    UnitDiff::IdPreserving {
        retired: Vec::new(),
        fresh: Vec::new(),
        retyped: vec![InstrId(1)],
    }
}

/// Runs the DICE benches: full recompute and incremental reopt.
// CEP:WHAT Measures both compilation routes and reports their ratio in
//        the main table.
// CEP:WHY The full bench times persist plus full evaluation of the
//        after graph; the incremental bench times only the redefinition
//        event on a prepared session, per sample, untimed setup.
// CEP:STATUS complete
// CEP:FAILURE Any machinery failure becomes a skip row via the harness.
// CEP:ASSUMES The gate routes the wide graph's event incrementally; the
//        row note records the actual route either way.
// CEP:COST O(samples x (setup + event)).
// CEP:EVIDENCE cargo run -q -p vortex-bench
// CEP:ID: BENCH-a09
pub fn run(rows: &mut Vec<Row>) {
    let row = measure_setup(
        "dice/full_recompute",
        "persist of the after graph plus the full query evaluation",
        2,
        7,
        || {
            let (graph, anchors) = bench_graph(100);
            let mut session =
                DiceSession::new(7, vec!["gvn_pass", "licm_pass"], Instrumentation::Poisoning);
            session.register_pass("gvn_pass", vec![QueryKind::GvnClass]);
            session.register_pass("licm_pass", vec![QueryKind::LicmFacts]);
            (session, graph, anchors)
        },
        |state| {
            let (session, graph, anchors) = state;
            session
                .persist_function(FID, graph, anchors, &TrapMap::new())
                .expect("persist");
            session
                .attach_query(FID, QueryKind::GvnClass, read_node_eval(NodeId(0), 1))
                .expect("attach");
            session.run_full(FID).expect("full run");
            session.results(FID).map_or(0, |r| crate::widen(r.len()))
        },
    );
    rows.push(row);

    let probe_session = prepared_session(1);
    let (mut probe, old) = probe_session;
    let report = probe
        .apply_redefinition(FID, &retype_diff(), &retype_parse(old), false)
        .expect("probe redefinition");
    let note = format!(
        "route: {:?}, red: {:?}, green: {:?}, cap held: {:?}",
        report.route,
        report.eval.as_ref().map(|e| e.red_evaluated),
        report.eval.as_ref().map(|e| e.green_reused),
        report.eval.as_ref().map(|e| e.cap_held)
    );
    let row = measure_setup(
        "dice/incremental_reopt",
        &note,
        2,
        7,
        || prepared_session(1),
        |state| {
            let (session, old) = state;
            let report = session
                .apply_redefinition(FID, &retype_diff(), &retype_parse(*old), false)
                .expect("redefinition");
            report.eval.map_or(0, |e| {
                crate::widen(e.red_evaluated) + crate::widen(e.green_reused)
            })
        },
    );
    rows.push(row);
}

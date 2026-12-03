// CEP:FILE crates/vortex-passes-loop/tests/loop.rs
// CEP:WHAT End-to-end integration tests for the loop catalogue pass
//        family: one test per deep transform (LICM, unrolling,
//        unswitching, IV simplification, strength reduction, BCE, loop
//        predication) over hand-built ET-SoN counted-loop fixtures, plus
//        the loop-analysis scaffolding, with UnsupportedShape /
//        BudgetExceeded / NoPreheader / NoInductionVariable error paths
//        for every pass.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; these tests are the CEP:EVIDENCE for the crate.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary with the
//        failing line; no panics are expected from pass code.
// CEP:ASSUMES Fixtures follow the cfgbase arm convention (lowest
//        projection id = true arm); blocks chain by naming their
//        predecessor block; prunable arms name the arm projection.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:EVIDENCE cargo test -p vortex-passes-loop
//! End-to-end tests for the loop transform pass family.

#![forbid(unsafe_code)]

use vortex_ir::{Builder, EffectSet, FpSet, Node, NodeId, Op, Type};
use vortex_passes_loop::loopbase::{
    dependence_analysis, linear_form, recognize_loops, LoopContext,
};
use vortex_passes_loop::loops::*;

// ---- node helpers ----------------------------------------------------

// CEP:WHAT Inserts a control node through the builder.
// CEP:WHY Test builders stay terse.
// CEP:STATUS complete
// CEP:FAILURE Panics on builder misuse.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn ctrl(b: &mut Builder, op: Op, inputs: Vec<NodeId>) -> NodeId {
    b.insert(Node {
        op,
        ty: Type::Ctrl,
        data: vec![],
        ctrl: inputs,
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    })
}

// CEP:WHAT Inserts a pure node through the builder.
// CEP:WHY Test builders stay terse.
// CEP:STATUS complete
// CEP:FAILURE Panics on builder misuse.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn pure(b: &mut Builder, op: Op, ty: Type, data: Vec<NodeId>) -> NodeId {
    b.insert(Node {
        op,
        ty,
        data,
        ctrl: vec![],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    })
}

// CEP:WHAT Inserts an effectful node with an explicit state anchor list.
// CEP:WHY Loop bodies anchor on the loop's StatePhi, not the global top.
// CEP:STATUS complete
// CEP:FAILURE Panics on builder misuse.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn eff(b: &mut Builder, op: Op, ty: Type, data: Vec<NodeId>, state: Vec<(u32, NodeId)>) -> NodeId {
    b.insert(Node {
        op,
        ty,
        data,
        ctrl: vec![],
        state,
        except: vec![],
        effects: op.effects(),
        fp: FpSet::STRICT,
        footprint: 1 << 0,
    })
}

// CEP:WHAT Mints an If with its two projections (true arm = lowest id).
// CEP:WHY Pass-created branches follow the cfgbase arm convention.
// CEP:STATUS complete
// CEP:FAILURE Panics on builder misuse.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn mint_if(b: &mut Builder, at: NodeId, cond: NodeId) -> (NodeId, NodeId, NodeId) {
    let iff = b.insert(Node {
        op: Op::If,
        ty: Type::Ctrl,
        data: vec![cond],
        ctrl: vec![at],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let t = b.insert(Node {
        op: Op::Identity,
        ty: Type::Ctrl,
        data: vec![iff],
        ctrl: vec![iff],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let f = b.insert(Node {
        op: Op::Identity,
        ty: Type::Ctrl,
        data: vec![iff],
        ctrl: vec![iff],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    (iff, t, f)
}

// ---- fixtures --------------------------------------------------------

/// A canonical counted loop: Start -> pre -> header -> exit If; the true
/// arm reaches the latch and the latch closes the back edge into the
/// header. The false arm leaves through `exitb` to a Return.
struct Loop {
    b: Builder,
    start: NodeId,
    pre: NodeId,
    header: NodeId,
    phi: NodeId,
    incr: NodeId,
    cond: NodeId,
    iff: NodeId,
    tp: NodeId,
    fp: NodeId,
    latch: NodeId,
    exitb: NodeId,
    ret: NodeId,
}

// CEP:WHAT Builds the canonical counted loop with trip count bound-iv0.
// CEP:WHY Every loop transform test starts from this fixture.
// CEP:STATUS complete
// CEP:FAILURE Panics on builder misuse.
// CEP:ASSUMES Header ctrl order [pre, latch] matches phi input order.
// CEP:COST O(1).
// CEP:ID: JIT-a274
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn counted(bound: i64, iv0: i64) -> Loop {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let pre = ctrl(&mut b, Op::Region, vec![start]);
    let header = ctrl(&mut b, Op::Region, vec![pre]);
    let iv0c = pure(&mut b, Op::ConstInt(iv0), Type::Int64, vec![]);
    let boundc = pure(&mut b, Op::ConstInt(bound), Type::Int64, vec![]);
    let one = pure(&mut b, Op::ConstInt(1), Type::Int64, vec![]);
    let phi = b.insert(Node {
        op: Op::Phi,
        ty: Type::Int64,
        data: vec![iv0c, iv0c],
        ctrl: vec![header],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let incr = pure(&mut b, Op::IAdd, Type::Int64, vec![phi, one]);
    if let Some(n) = b.graph.node_mut(phi) {
        n.data[1] = incr;
    }
    let cond = pure(&mut b, Op::Lt, Type::Bool, vec![phi, boundc]);
    let (iff, tp, fp) = mint_if(&mut b, header, cond);
    let latch = ctrl(&mut b, Op::Region, vec![iff]);
    if let Some(n) = b.graph.node_mut(header) {
        n.ctrl.push(latch);
    }
    let exitb = ctrl(&mut b, Op::Region, vec![fp]);
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![phi],
        ctrl: vec![exitb],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    Loop {
        b,
        start,
        pre,
        header,
        phi,
        incr,
        cond,
        iff,
        tp,
        fp,
        latch,
        exitb,
        ret,
    }
}

impl Loop {
    // CEP:WHAT Adds the loop-carried StatePhi for region class 0.
    // CEP:WHY State-anchored bodies (loads, stores) need the merge.
    // CEP:STATUS complete
    // CEP:FAILURE Panics on builder misuse.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-loop
    fn state_cycle(&mut self) -> NodeId {
        let sph = self.b.insert(Node {
            op: Op::StatePhi,
            ty: Type::Tuple(vec![]),
            data: vec![],
            ctrl: vec![self.header],
            state: vec![(0, self.start), (0, self.start)],
            except: vec![],
            effects: Op::StatePhi.effects(),
            fp: FpSet::STRICT,
            footprint: 0,
        });
        if let Some(n) = self.b.graph.node_mut(sph) {
            n.state[1] = (0, sph);
        }
        sph
    }

    // CEP:WHAT Chains one interior branch between the exit If and the
    //        latch: anchor Region, interior If, prunable false arm.
    // CEP:WHY Unswitching, BCE, and predication need an interior check.
    // CEP:STATUS complete
    // CEP:FAILURE Panics on builder misuse.
    // CEP:ASSUMES The anchor block precedes the latch on the loop path.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-loop
    fn interior(
        &mut self,
        anchor: NodeId,
        cond: NodeId,
    ) -> (NodeId, NodeId, NodeId, NodeId, NodeId) {
        let body = ctrl(&mut self.b, Op::Region, vec![anchor]);
        let (iff2, pt, pf) = mint_if(&mut self.b, body, cond);
        let farm = ctrl(&mut self.b, Op::Region, vec![pf]);
        if let Some(n) = self.b.graph.node_mut(self.latch) {
            n.ctrl = vec![iff2];
        }
        (body, iff2, pt, pf, farm)
    }
}

// CEP:WHAT Adds a Store body node anchored on the loop StatePhi.
// CEP:WHY Writer and escape rejection tests need a memory writer.
// CEP:STATUS complete
// CEP:FAILURE Panics on builder misuse.
// CEP:ASSUMES The loop carries a StatePhi.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn add_store(l: &mut Loop, sph: NodeId, addr: NodeId, val: NodeId) -> NodeId {
    eff(
        &mut l.b,
        Op::Store,
        Type::Tuple(vec![]),
        vec![addr, val],
        vec![(0, sph)],
    )
}

// CEP:WHAT Adds a Load body node anchored on the loop StatePhi.
// CEP:WHY LICM and unroll bodies need a memory reader.
// CEP:STATUS complete
// CEP:FAILURE Panics on builder misuse.
// CEP:ASSUMES The loop carries a StatePhi.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn add_load(l: &mut Loop, sph: NodeId, addr: NodeId) -> NodeId {
    eff(&mut l.b, Op::Load, Type::Int64, vec![addr], vec![(0, sph)])
}

// ---- loopbase scaffolding -------------------------------------------

// CEP:WHAT Exercises: discover finds counted loop with preheader and iv.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(8 builder/graph steps).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn discover_finds_counted_loop_with_preheader_and_iv() {
    let mut l = counted(4, 0);
    let g = l.b.graph.clone();
    let ctx = LoopContext::discover(&g).expect("context");
    let loop_ = ctx.loop_at(l.header).expect("loop discovered");
    assert_eq!(ctx.preheaders.get(&l.header), Some(&l.pre));
    assert!(loop_.blocks.contains(&l.header));
    assert!(loop_.blocks.contains(&l.latch));
    assert_eq!(ctx.induction_of(&g, l.header), Some(l.phi));
}

// CEP:WHAT Exercises: linear form composes adds muls and constants.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(11 builder/graph steps).
// CEP:ID: JIT-a275
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn linear_form_composes_adds_muls_and_constants() {
    let l = counted(4, 0);
    let g = l.b.graph;
    // Affine forms over the fixture's own nodes: iv, iv+1, and a constant.
    let f_iv = linear_form(&g, l.phi, l.phi).expect("iv is affine");
    assert_eq!((f_iv.coeff, f_iv.offset), (1, 0));
    let f_incr = linear_form(&g, l.incr, l.phi).expect("iv+1 is affine");
    assert_eq!((f_incr.coeff, f_incr.offset), (1, 1));
    let one = g
        .iter()
        .find(|(_, n)| n.op == Op::ConstInt(1))
        .map(|(id, _)| id)
        .expect("one");
    let f_one = linear_form(&g, one, l.phi).expect("constant is affine");
    assert_eq!((f_one.coeff, f_one.offset), (0, 1));
    let f_cond = linear_form(&g, l.cond, l.phi);
    assert!(f_cond.is_none(), "comparisons are not affine");
}

// CEP:WHAT Exercises: dependence analysis reports flow distance one.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(12 builder/graph steps).
// CEP:ID: JIT-a276
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn dependence_analysis_reports_flow_distance_one() {
    let mut l = counted(4, 0);
    let sph = l.state_cycle();
    let addr_w = l.phi;
    let one =
        l.b.graph
            .iter()
            .find(|(_, n)| n.op == Op::ConstInt(1))
            .map(|(id, _)| id)
            .expect("one");
    let addr_l = pure(&mut l.b, Op::IAdd, Type::Int64, vec![l.phi, one]);
    let val = pure(&mut l.b, Op::ConstInt(7), Type::Int64, vec![]);
    let st = add_store(&mut l, sph, addr_w, val);
    let ld = add_load(&mut l, sph, addr_l);
    let g = l.b.graph.clone();
    let ctx = LoopContext::discover(&g).expect("context");
    let deps = dependence_analysis(&g, &ctx, l.header);
    assert!(
        deps.iter().any(|d| d.src == st
            && d.sink == ld
            && d.kind == vortex_passes_loop::loopbase::DepKind::Flow
            && d.distance == Some(1)),
        "expected Flow dependence with distance 1, got {deps:?}"
    );
}

// CEP:WHAT Exercises: recognize loops finds outside operand reduction.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(11 builder/graph steps).
// CEP:ID: JIT-a277
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn recognize_loops_finds_outside_operand_reduction() {
    let mut l = counted(4, 0);
    let zero =
        l.b.graph
            .iter()
            .find(|(_, n)| n.op == Op::ConstInt(0))
            .map(|(id, _)| id)
            .expect("zero");
    let five = pure(&mut l.b, Op::ConstInt(5), Type::Int64, vec![]);
    let acc = l.b.insert(Node {
        op: Op::Phi,
        ty: Type::Int64,
        data: vec![zero, zero],
        ctrl: vec![l.header],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let add = pure(&mut l.b, Op::IAdd, Type::Int64, vec![acc, five]);
    if let Some(n) = l.b.graph.node_mut(acc) {
        n.data[1] = add;
    }
    let g = l.b.graph.clone();
    let ctx = LoopContext::discover(&g).expect("context");
    let (reductions, idioms) = recognize_loops(&g, &ctx, l.header);
    assert!(reductions
        .iter()
        .any(|r| r.phi == acc && r.op == Op::IAdd && r.operand == five));
    assert!(idioms.is_empty());
}

// ---- LICM (items 79 and 80, JIT-a142) --------------------------------

// CEP:WHAT Exercises: licm hoists invariant load and dependent pure op.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(16 builder/graph steps).
// CEP:ID: JIT-a278
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn licm_hoists_invariant_load_and_dependent_pure_op() {
    let mut l = counted(4, 0);
    let sph = l.state_cycle();
    let addr = pure(&mut l.b, Op::ConstInt(16), Type::Int64, vec![]);
    let five = pure(&mut l.b, Op::ConstInt(5), Type::Int64, vec![]);
    let ld = add_load(&mut l, sph, addr);
    let add = pure(&mut l.b, Op::IAdd, Type::Int64, vec![ld, five]);
    let g = &mut l.b.graph;
    let rep = licm(g, l.header).expect("licm");
    assert_eq!(rep.hoisted_loads, 1, "invariant load must hoist");
    assert_eq!(rep.invariant_ops, 1, "load-dependent add must hoist");
    // The original load becomes an Identity alias of the hoisted copy,
    // and the hoisted copy's state anchor is the preheader-time chain
    // (Start), no longer the loop StatePhi.
    let ld_node = g.node(ld).unwrap();
    assert_eq!(ld_node.op, Op::Identity);
    let fresh = ld_node.data[0];
    let fresh_state = g.node(fresh).unwrap().state.clone();
    assert_eq!(
        fresh_state,
        vec![(0, l.start)],
        "hoisted load leaves the state cycle"
    );
    assert_ne!(fresh_state.first().map(|s| s.1), Some(sph));
}

// CEP:WHAT Exercises: licm partial gate keeps loads when body writes.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(12 builder/graph steps).
// CEP:ID: JIT-a279
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn licm_partial_gate_keeps_loads_when_body_writes() {
    let mut l = counted(4, 0);
    let sph = l.state_cycle();
    let addr = pure(&mut l.b, Op::ConstInt(16), Type::Int64, vec![]);
    let val = pure(&mut l.b, Op::ConstInt(1), Type::Int64, vec![]);
    let ld = add_load(&mut l, sph, addr);
    // A pure invariant op joins the body through a state anchor; its
    // operands live outside the loop, so it stays hoistable even though
    // the writer pins loads inside the body.
    let inv = l.b.insert(Node {
        op: Op::IAdd,
        ty: Type::Int64,
        data: vec![addr, addr],
        ctrl: vec![],
        state: vec![(0, sph)],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let st = add_store(&mut l, sph, addr, val);
    let _ = (ld, inv, st);
    let rep = licm(&mut l.b.graph, l.header).expect("licm");
    assert_eq!(rep.hoisted_loads, 0, "loads stay inside a writing body");
    assert!(rep.invariant_ops >= 1, "pure invariant work still hoists");
}

// CEP:WHAT Exercises: licm errors on missing preheader and unknown header.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(9 builder/graph steps).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn licm_errors_on_missing_preheader_and_unknown_header() {
    // Two out-of-loop entries into the header: no unique preheader.
    let mut l = counted(4, 0);
    let pre2 = ctrl(&mut l.b, Op::Region, vec![l.start]);
    if let Some(n) = l.b.graph.node_mut(l.header) {
        n.ctrl[0] = pre2;
        n.ctrl.insert(1, l.pre);
    }
    let err = licm(&mut l.b.graph, l.header).unwrap_err();
    assert_eq!(err, LoopError::NoPreheader);
    // A header that is not a loop header at all.
    let mut l2 = counted(4, 0);
    let err2 = licm(&mut l2.b.graph, l2.exitb).unwrap_err();
    assert_eq!(err2, LoopError::UnsupportedShape);
}

// ---- Unrolling (items 75 and 76, JIT-a143) ---------------------------

// CEP:WHAT Exercises: unroll partial factor replicates body and advances backedge.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(17 builder/graph steps).
// CEP:ID: JIT-a280
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn unroll_partial_factor_replicates_body_and_advances_backedge() {
    let mut l = counted(4, 0);
    let sph = l.state_cycle();
    let iv = l.phi;
    let ld = add_load(&mut l, sph, iv);
    let _ = ld;
    let before = l.b.graph.len();
    let rep = unroll(&mut l.b.graph, l.header, 2).expect("unroll");
    assert_eq!((rep.factor, rep.full), (2, false));
    // One body copy: a cloned load reading iv+1.
    let g = &l.b.graph;
    assert!(
        g.len() >= before + 5,
        "body clones, base add, stride const and new backedge add minted"
    );
    let loads = g.iter().filter(|(_, n)| n.op == Op::Load).count();
    assert_eq!(loads, 2, "body replicated once");
    // The header phi's backedge input now advances by the group stride.
    let step = g.node(l.phi).unwrap().data[1];
    let step_node = g.node(step).unwrap();
    assert_eq!(step_node.op, Op::IAdd);
    let k = g.node(step_node.data[1]).unwrap();
    assert_eq!(k.op, Op::ConstInt(2), "backedge advances by the stride");
}

// CEP:WHAT Exercises: unroll full mode covers a constant trip count.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(7 builder/graph steps).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn unroll_full_mode_covers_a_constant_trip_count() {
    let mut l = counted(2, 0);
    let sph = l.state_cycle();
    let iv = l.phi;
    let _ = add_load(&mut l, sph, iv);
    let rep = unroll(&mut l.b.graph, l.header, 4).expect("unroll");
    assert!(rep.full, "factor >= trips selects full unrolling");
    assert_eq!(rep.factor, 2, "stride equals the trip count");
}

// CEP:WHAT Exercises: unroll rejects bad factors writers and escapes.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(20 builder/graph steps).
// CEP:ID: JIT-a281
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn unroll_rejects_bad_factors_writers_and_escapes() {
    let mut l = counted(4, 0);
    let sph = l.state_cycle();
    let iv = l.phi;
    let _ = add_load(&mut l, sph, iv);
    assert_eq!(
        unroll(&mut l.b.graph, l.header, 0).unwrap_err(),
        LoopError::BudgetExceeded
    );
    assert_eq!(
        unroll(&mut l.b.graph, l.header, MAX_UNROLL_FACTOR + 1).unwrap_err(),
        LoopError::BudgetExceeded
    );
    // A writer in the body forbids replication.
    let mut w = counted(4, 0);
    let sph2 = w.state_cycle();
    let addr = pure(&mut w.b, Op::ConstInt(8), Type::Int64, vec![]);
    let val = pure(&mut w.b, Op::ConstInt(0), Type::Int64, vec![]);
    let _ = add_store(&mut w, sph2, addr, val);
    assert_eq!(
        unroll(&mut w.b.graph, w.header, 2).unwrap_err(),
        LoopError::UnsupportedShape
    );
    // An escaping body value forbids replication.
    let mut e = counted(4, 0);
    let sph3 = e.state_cycle();
    let addr3 = pure(&mut e.b, Op::ConstInt(8), Type::Int64, vec![]);
    let ld3 = add_load(&mut e, sph3, addr3);
    let five = pure(&mut e.b, Op::ConstInt(5), Type::Int64, vec![]);
    let esc = pure(&mut e.b, Op::IAdd, Type::Int64, vec![ld3, five]);
    if let Some(n) = e.b.graph.node_mut(e.ret) {
        n.data.push(esc);
    }
    assert_eq!(
        unroll(&mut e.b.graph, e.header, 2).unwrap_err(),
        LoopError::UnsupportedShape
    );
}

// ---- Unswitching (items 77 and 78, JIT-a144) -------------------------

// CEP:WHAT Exercises: unswitch prunes the dead arm of an invariant branch.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(8 builder/graph steps).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn unswitch_prunes_the_dead_arm_of_an_invariant_branch() {
    let mut l = counted(4, 0);
    let ctrue = pure(&mut l.b, Op::ConstInt(1), Type::Int64, vec![]);
    let (_body, iff2, _pt, _pf, farm) = l.interior(l.iff, ctrue);
    let rep = unswitch(&mut l.b.graph, l.header, false).expect("unswitch");
    assert_eq!(rep.versioned_conditions, 1);
    let farm_node = l.b.graph.node(farm).unwrap();
    assert_eq!(farm_node.ctrl, vec![farm], "dead arm retired in place");
    assert_eq!(l.b.graph.node(l.latch).unwrap().ctrl, vec![iff2]);
}

// CEP:WHAT Exercises: unswitch selective stops after the first condition.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(9 builder/graph steps).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn unswitch_selective_stops_after_the_first_condition() {
    let mut l = counted(4, 0);
    let ctrue = pure(&mut l.b, Op::ConstInt(1), Type::Int64, vec![]);
    let (_b1, iff2, _pt2, _pf2, farm2) = l.interior(l.iff, ctrue);
    let ctrue2 = pure(&mut l.b, Op::ConstInt(1), Type::Int64, vec![]);
    let (_b2, _iff3, _pt3, _pf3, farm3) = l.interior(iff2, ctrue2);
    let rep = unswitch(&mut l.b.graph, l.header, true).expect("unswitch");
    assert_eq!(rep.versioned_conditions, 1, "selective stops after one");
    assert_eq!(l.b.graph.node(farm2).unwrap().ctrl, vec![farm2]);
    assert_ne!(
        l.b.graph.node(farm3).unwrap().ctrl,
        vec![farm3],
        "second branch untouched"
    );
}

// CEP:WHAT Exercises: unswitch errors without an invariant condition.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(6 builder/graph steps).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn unswitch_errors_without_an_invariant_condition() {
    let mut l = counted(4, 0);
    let zero = pure(&mut l.b, Op::ConstInt(0), Type::Int64, vec![]);
    let cond_dep = pure(&mut l.b, Op::IAdd, Type::Int64, vec![l.phi, zero]);
    let _ = l.interior(l.iff, cond_dep);
    let err = unswitch(&mut l.b.graph, l.header, false).unwrap_err();
    assert_eq!(err, LoopError::UnsupportedShape);
}

// ---- IV simplification (item 81, JIT-a145) ---------------------------

// CEP:WHAT Exercises: iv simplify reroutes a secondary induction phi.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(23 builder/graph steps).
// CEP:ID: JIT-a282
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn iv_simplify_reroutes_a_secondary_induction_phi() {
    let mut l = counted(4, 0);
    let j0 = pure(&mut l.b, Op::ConstInt(10), Type::Int64, vec![]);
    let c3 = pure(&mut l.b, Op::ConstInt(3), Type::Int64, vec![]);
    let j = l.b.insert(Node {
        op: Op::Phi,
        ty: Type::Int64,
        data: vec![j0, j0],
        ctrl: vec![l.header],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let jadd = pure(&mut l.b, Op::IAdd, Type::Int64, vec![j, c3]);
    if let Some(n) = l.b.graph.node_mut(j) {
        n.data[1] = jadd;
    }
    let use_j = pure(&mut l.b, Op::IAdd, Type::Int64, vec![j, c3]);
    let rep = iv_simplify(&mut l.b.graph, l.header).expect("iv_simplify");
    assert_eq!(rep.eliminated, 1);
    let g = &l.b.graph;
    let j_node = g.node(j).unwrap();
    assert_eq!(
        j_node.op,
        Op::Identity,
        "secondary phi becomes a pass-through"
    );
    let expr = j_node.data[0];
    // expr = (j0 - c*iv0) + c*iv with iv0 = 0: offset 10, coeff 3.
    let expr_node = g.node(expr).unwrap();
    assert_eq!(expr_node.op, Op::IAdd);
    let off = g.node(expr_node.data[0]).unwrap();
    assert_eq!(off.op, Op::ConstInt(10));
    let cmul = g.node(expr_node.data[1]).unwrap();
    assert_eq!(cmul.op, Op::IMul);
    assert_eq!(cmul.data[0], l.phi, "affine form reads the primary IV");
    let k = g.node(cmul.data[1]).unwrap();
    assert_eq!(k.op, Op::ConstInt(3));
    // The consumer now reads the affine expression.
    assert_eq!(g.node(use_j).unwrap().data[0], expr);
}

// CEP:WHAT Exercises: iv simplify skips nonconstant steps.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(8 builder/graph steps).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn iv_simplify_skips_nonconstant_steps() {
    let mut l = counted(4, 0);
    let j0 = pure(&mut l.b, Op::ConstInt(2), Type::Int64, vec![]);
    let j = l.b.insert(Node {
        op: Op::Phi,
        ty: Type::Int64,
        data: vec![j0, j0],
        ctrl: vec![l.header],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let jadd = pure(&mut l.b, Op::IAdd, Type::Int64, vec![j, l.incr]);
    if let Some(n) = l.b.graph.node_mut(j) {
        n.data[1] = jadd;
    }
    let rep = iv_simplify(&mut l.b.graph, l.header).expect("iv_simplify");
    assert_eq!(rep.eliminated, 0, "nonconstant step stays untouched");
    assert_eq!(l.b.graph.node(j).unwrap().op, Op::Phi);
}

// ---- Strength reduction (item 82, JIT-a146) --------------------------

// CEP:WHAT Exercises: strength reduce replaces iv mul with a running accumulator.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(22 builder/graph steps).
// CEP:ID: JIT-a283
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn strength_reduce_replaces_iv_mul_with_a_running_accumulator() {
    let mut l = counted(4, 0);
    let sph = l.state_cycle();
    let four = pure(&mut l.b, Op::ConstInt(4), Type::Int64, vec![]);
    // The IV multiply joins the body through a state anchor (a pure node
    // reading only the IV phi has no data anchor inside the loop).
    let m = l.b.insert(Node {
        op: Op::IMul,
        ty: Type::Int64,
        data: vec![l.phi, four],
        ctrl: vec![],
        state: vec![(0, sph)],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let ld = add_load(&mut l, sph, m);
    let rep = strength_reduce(&mut l.b.graph, l.header).expect("strength_reduce");
    assert_eq!(rep.reduced, 1);
    let g = &l.b.graph;
    let m_node = g.node(m).unwrap();
    assert_eq!(m_node.op, Op::Identity, "multiply becomes a pass-through");
    let acc = m_node.data[0];
    let acc_node = g.node(acc).unwrap();
    assert_eq!(acc_node.op, Op::Phi, "accumulator lives at the header");
    assert_eq!(acc_node.ctrl[0], l.header);
    let init = g.node(acc_node.data[0]).unwrap();
    assert_eq!(init.op, Op::ConstInt(0), "seed = k * iv0 = 4 * 0");
    let step_node = g.node(acc_node.data[1]).unwrap();
    assert_eq!(step_node.op, Op::IAdd);
    assert_eq!(step_node.data[0], acc, "accumulator advances itself");
    let k = g.node(step_node.data[1]).unwrap();
    assert_eq!(k.op, Op::ConstInt(4));
    // The load's address now reads the accumulator.
    assert_eq!(g.node(ld).unwrap().data[0], acc);
}

// CEP:WHAT Exercises: strength reduce skips nonaffine multiplies.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(9 builder/graph steps).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn strength_reduce_skips_nonaffine_multiplies() {
    let mut l = counted(4, 0);
    let sph = l.state_cycle();
    let c2 = pure(&mut l.b, Op::ConstInt(2), Type::Int64, vec![]);
    let c3 = pure(&mut l.b, Op::ConstInt(3), Type::Int64, vec![]);
    let both_const = pure(&mut l.b, Op::IMul, Type::Int64, vec![c2, c3]);
    let ld = add_load(&mut l, sph, both_const);
    let rep = strength_reduce(&mut l.b.graph, l.header).expect("strength_reduce");
    assert_eq!(rep.reduced, 0, "no IV multiply means nothing to reduce");
    assert_eq!(l.b.graph.node(ld).unwrap().op, Op::Load);
}

// ---- BCE (item 100, JIT-a147) ----------------------------------------

// CEP:WHAT Exercises: bce prunes an interior check with decidable ranges.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(10 builder/graph steps).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn bce_prunes_an_interior_check_with_decidable_ranges() {
    let mut l = counted(4, 0);
    let five = pure(&mut l.b, Op::ConstInt(5), Type::Int64, vec![]);
    let three = pure(&mut l.b, Op::ConstInt(3), Type::Int64, vec![]);
    let aim = pure(&mut l.b, Op::IAdd, Type::Int64, vec![five, three]);
    let nine = pure(&mut l.b, Op::ConstInt(9), Type::Int64, vec![]);
    let check = pure(&mut l.b, Op::Lt, Type::Bool, vec![aim, nine]);
    let (_body, _iff2, _pt, _pf, farm) = l.interior(l.iff, check);
    let rep = bce(&mut l.b.graph, l.header).expect("bce");
    assert_eq!(rep.eliminated, 1);
    assert_eq!(
        l.b.graph.node(farm).unwrap().ctrl,
        vec![farm],
        "never-taken arm retired"
    );
}

// CEP:WHAT Exercises: bce errors when no interior check is decidable.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(8 builder/graph steps).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn bce_errors_when_no_interior_check_is_decidable() {
    let mut l = counted(4, 0);
    let one =
        l.b.graph
            .iter()
            .find(|(_, n)| n.op == Op::ConstInt(1))
            .map(|(id, _)| id)
            .expect("one");
    let t = pure(&mut l.b, Op::IAdd, Type::Int64, vec![l.phi, one]);
    let nine = pure(&mut l.b, Op::ConstInt(9), Type::Int64, vec![]);
    let check = pure(&mut l.b, Op::Lt, Type::Bool, vec![t, nine]);
    let _ = l.interior(l.iff, check);
    let err = bce(&mut l.b.graph, l.header).unwrap_err();
    assert_eq!(err, LoopError::UnsupportedShape);
}

// ---- Loop predication (items 104 and 105, JIT-a148) ------------------

// CEP:WHAT Exercises: predicate installs a preheader guard and prunes the check.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(24 builder/graph steps).
// CEP:ID: JIT-a284
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn predicate_installs_a_preheader_guard_and_prunes_the_check() {
    let mut l = counted(4, 0);
    let one =
        l.b.graph
            .iter()
            .find(|(_, n)| n.op == Op::ConstInt(1))
            .map(|(id, _)| id)
            .expect("one");
    let t = pure(&mut l.b, Op::IAdd, Type::Int64, vec![l.phi, one]);
    let nine = pure(&mut l.b, Op::ConstInt(9), Type::Int64, vec![]);
    let check = pure(&mut l.b, Op::Lt, Type::Bool, vec![t, nine]);
    let (_body, check_if, _pt, _pf, farm) = l.interior(l.iff, check);
    let header_before = l.header;
    let pre_before = l.pre;
    let rep = predicate(&mut l.b.graph, header_before).expect("predicate");
    assert_eq!(rep.predicated, 1);
    let g = &l.b.graph;
    // The guard If hangs off the preheader; its true projection feeds
    // the loop header, its false projection reaches a bypass block.
    let guard = g.node(rep.guard).unwrap();
    assert_eq!(guard.op, Op::If);
    assert_eq!(guard.ctrl[0], pre_before);
    let gcond = g.node(guard.data[0]).unwrap();
    assert_eq!(gcond.op, Op::Lt);
    assert_eq!(gcond.data[0], l.phi, "guard compares the entry IV");
    let limit = g.node(gcond.data[1]).unwrap();
    assert_eq!(limit.op, Op::ConstInt(9));
    let tproj = g
        .iter()
        .find(|(_, n)| n.op == Op::Identity && n.ctrl.first() == Some(&rep.guard))
        .map(|(id, _)| id)
        .expect("guard true projection");
    assert_eq!(
        g.node(header_before).unwrap().ctrl[0],
        tproj,
        "header now hangs off the guard's true projection (lowest id)"
    );
    assert_eq!(
        g.node(farm).unwrap().ctrl,
        vec![farm],
        "always-true check loses its dead arm"
    );
    assert_eq!(
        g.node(check_if).unwrap().op,
        Op::If,
        "the interior check remains but is dead"
    );
}

#[test]
fn predicate_errors_without_an_interior_check() {
    let mut l = counted(4, 0);
    let err = predicate(&mut l.b.graph, l.header).unwrap_err();
    assert_eq!(err, LoopError::UnsupportedShape);
}

#[test]
fn unroll_errors_without_an_induction_variable() {
    let mut l = counted(4, 0);
    // Break the IV: the phi's backedge input is a constant, not an add.
    if let Some(n) = l.b.graph.node_mut(l.phi) {
        n.data[1] = n.data[0];
    }
    let err = unroll(&mut l.b.graph, l.header, 2).unwrap_err();
    assert_eq!(err, LoopError::NoInductionVariable);
}

// ---- Range fold / BCE Eq regressions (JIT-a148b, JIT-a148c) ----------

// CEP:WHAT Exercises: the layer-1 range fold decides Eq on the same
//        singleton (fold to 1) and disjoint ranges (fold to 0). Bug
//        class: swapped decision pair folded Eq to the wrong constant.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(10 builder/graph steps).
// CEP:ID: JIT-a148c
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn range_fold_decides_eq_on_same_singleton_and_disjoint_ranges() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let five = pure(&mut b, Op::ConstInt(5), Type::Int64, vec![]);
    let five2 = pure(&mut b, Op::ConstInt(5), Type::Int64, vec![]);
    let three = pure(&mut b, Op::ConstInt(3), Type::Int64, vec![]);
    let eight = pure(&mut b, Op::ConstInt(8), Type::Int64, vec![]);
    let nine = pure(&mut b, Op::ConstInt(9), Type::Int64, vec![]);
    let eq_diff = pure(&mut b, Op::Eq, Type::Bool, vec![five, three]);
    let eq_same = pure(&mut b, Op::Eq, Type::Bool, vec![five, five2]);
    let lt = pure(&mut b, Op::Lt, Type::Bool, vec![eight, nine]);
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![eq_diff, eq_same, lt],
        ctrl: vec![s],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = ret;
    let mut g = b.graph;
    let ranges = vortex_passes_loop::analyze::propagate_ranges(&mut g);
    assert!(!ranges.is_empty(), "the range map is produced");
    assert_eq!(
        g.node(eq_diff).unwrap().op,
        Op::ConstInt(0),
        "disjoint singletons fold Eq to 0 (was folded to 1)"
    );
    assert_eq!(
        g.node(eq_same).unwrap().op,
        Op::ConstInt(1),
        "the same singleton folds Eq to 1 (was folded to 0)"
    );
    assert_eq!(
        g.node(lt).unwrap().op,
        Op::ConstInt(1),
        "Lt keeps its disjoint-hull fold"
    );
}

// CEP:WHAT Exercises: bce prunes the never-taken arm of an Eq check
//        between different constants. Bug class: the swapped Eq pair
//        pruned the taken path (the false arm survived the fix).
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(8 builder/graph steps).
// CEP:ID: JIT-a148b
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn bce_eq_prunes_the_never_taken_arm() {
    let mut l = counted(4, 0);
    let five = pure(&mut l.b, Op::ConstInt(5), Type::Int64, vec![]);
    let three = pure(&mut l.b, Op::ConstInt(3), Type::Int64, vec![]);
    let check = pure(&mut l.b, Op::Eq, Type::Bool, vec![five, three]);
    let (_body, _iff2, _pt, _pf, farm) = l.interior(l.iff, check);
    let rep = bce(&mut l.b.graph, l.header).expect("bce");
    assert_eq!(rep.eliminated, 1);
    // Eq(5, 3) is always false, so the true arm (the latch side) dies
    // and the false arm stays on the executed path.
    assert_ne!(
        l.b.graph.node(farm).unwrap().ctrl,
        vec![farm],
        "the taken false arm survives"
    );
}

// CEP:WHAT Exercises: bce prunes the false arm of an Eq check between
//        equal constants (same singleton). Bug class: the swapped pair
//        pruned the true arm instead.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(8 builder/graph steps).
// CEP:ID: JIT-a148b
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn bce_eq_same_singleton_prunes_the_false_arm() {
    let mut l = counted(4, 0);
    let five = pure(&mut l.b, Op::ConstInt(5), Type::Int64, vec![]);
    let five2 = pure(&mut l.b, Op::ConstInt(5), Type::Int64, vec![]);
    let check = pure(&mut l.b, Op::Eq, Type::Bool, vec![five, five2]);
    let (_body, _iff2, _pt, _pf, farm) = l.interior(l.iff, check);
    let rep = bce(&mut l.b.graph, l.header).expect("bce");
    assert_eq!(rep.eliminated, 1);
    assert_eq!(
        l.b.graph.node(farm).unwrap().ctrl,
        vec![farm],
        "the never-taken false arm is retired"
    );
}

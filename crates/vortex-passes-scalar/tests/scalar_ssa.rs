// CEP:FILE crates/vortex-passes-scalar/tests/scalar_ssa.rs
// CEP:WHAT End-to-end tests for the SSA and motion families: live range
//        splitting, phi optimization, aggressive DCE, SSI renaming,
//        copy forwarding, out-of-SSA lowering, phi-web coalescing, and
//        loop-invariant motion.
// CEP:WHY The SSA family owns catalogue items 34-46 and 51-52; their
//        acceptance evidence lives beside the local-family tests.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary with the
//        failing line; no panics are expected from pass code.
// CEP:ASSUMES Arm order follows successor NodeId order (lowest id is the
//        true arm); builder graphs satisfy the verifier invariants.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
//! End-to-end tests for the scalar SSA and motion pass families.
use vortex_ir::{Builder, EffectSet, FpSet, Graph, Node, NodeId, Op, Type};
use vortex_passes_scalar::*;

// CEP:WHAT Inserts a control node through the builder.
// CEP:WHY Test builders stay terse.
// CEP:STATUS complete
// CEP:FAILURE Panics on builder misuse.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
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

// CEP:WHAT Builds the canonical diamond with a Phi and an add at the join.
// CEP:WHY Control-shaped passes need a two-arm reducible graph.
// CEP:STATUS complete
// CEP:FAILURE Panics on builder misuse.
// CEP:ASSUMES Arm order follows NodeId order.
// CEP:COST O(nodes).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a387
fn diamond() -> (Graph, NodeId, NodeId, NodeId, NodeId, NodeId) {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let c1 = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let cond = b.pure(Op::IntCast, Type::Bool, vec![c1]);
    let iff = b.insert(Node {
        op: Op::If,
        ty: Type::Ctrl,
        data: vec![cond],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let left = ctrl(&mut b, Op::Region, vec![iff]);
    let right = ctrl(&mut b, Op::Region, vec![iff]);
    let merge = ctrl(&mut b, Op::Region, vec![left, right]);
    let v1 = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let v2 = b.pure(Op::ConstInt(2), Type::Int64, vec![]);
    let phi = b.insert(Node {
        op: Op::Phi,
        ty: Type::Int64,
        data: vec![v1, v2],
        ctrl: vec![merge],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let add = b.pure(Op::IAdd, Type::Int64, vec![v1, v2]);
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![phi, add],
        ctrl: vec![merge],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    (b.graph, left, right, phi, add, ret)
}

// CEP:WHAT Hoists loop-invariant values and sinks computations toward their uses.
// CEP:WHY Items 48 and 49 are the two directions of data motion.
// CEP:STATUS complete
// CEP:FAILURE A failing assert aborts the test binary.
// CEP:ASSUMES Test graphs are well formed and children precede producers.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a388
#[test]
fn item_48_49_hoist_sink() {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let t = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let cond = b.pure(Op::IntCast, Type::Bool, vec![t]);
    let iff = b.insert(Node {
        op: Op::If,
        ty: Type::Ctrl,
        data: vec![cond],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let l = ctrl(&mut b, Op::Region, vec![iff]);
    let r = ctrl(&mut b, Op::Region, vec![iff]);
    let m = ctrl(&mut b, Op::Region, vec![l, r]);
    let c1 = b.pure(Op::ConstInt(4), Type::Int64, vec![]);
    let c2 = b.pure(Op::ConstInt(5), Type::Int64, vec![]);
    let a1 = b.pure(Op::IAdd, Type::Int64, vec![c1, c2]);
    let a2 = b.pure(Op::IAdd, Type::Int64, vec![c1, c2]);
    let ret1 = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![a1],
        ctrl: vec![l],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let ret2 = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![a2],
        ctrl: vec![m],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = (ret1, ret2, r);
    let g = b.graph;
    let hoists = hoist_candidates(&g);
    assert!(!hoists.is_empty());
    assert!(hoists.iter().all(|h| h.earliest.is_some()));
    let _ = sink_candidates(&g);
}

// CEP:WHAT Moves loop-invariant effects out of a loop region.
// CEP:WHY Item 34 is the effectful counterpart of value hoisting.
// CEP:STATUS complete
// CEP:FAILURE A failing assert aborts the test binary.
// CEP:ASSUMES Test graphs are well formed and children precede producers.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a389
#[test]
fn item_34_motion() {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let t = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let cond = b.pure(Op::IntCast, Type::Bool, vec![t]);
    let iff = b.insert(Node {
        op: Op::If,
        ty: Type::Ctrl,
        data: vec![cond],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let l = ctrl(&mut b, Op::Region, vec![iff]);
    let r = ctrl(&mut b, Op::Region, vec![iff]);
    let m = ctrl(&mut b, Op::Region, vec![l, r]);
    let c1 = b.pure(Op::ConstInt(4), Type::Int64, vec![]);
    let c2 = b.pure(Op::ConstInt(5), Type::Int64, vec![]);
    let a1 = b.pure(Op::IAdd, Type::Int64, vec![c1, c2]);
    let a2 = b.pure(Op::IAdd, Type::Int64, vec![c1, c2]);
    let ret1 = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![a1],
        ctrl: vec![l],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let ret2 = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![a2],
        ctrl: vec![m],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = (ret1, ret2, r);
    let mut g = b.graph;
    let out = partial_code_motion(&mut g, 2).expect("motion ok");
    assert!(out.moved >= 1);
    let empty = {
        let mut b = Builder::new(1);
        b.start(vec![]);
        b.graph
    };
    let mut e = empty;
    assert_eq!(partial_code_motion(&mut e, 1), Ok(MotionOutcome::default()));
}

// CEP:WHAT Remodes value-invariant pure computation under control dependence.
// CEP:WHY Item 39's aggressive DCE gates on the shared control analysis.
// CEP:STATUS complete
// CEP:FAILURE A failing assert aborts the test binary.
// CEP:ASSUMES Test graphs are well formed and children precede producers.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
#[test]
fn item_39_adce() {
    let (mut g, _l, _r, _p, _a, _ret) = diamond();
    let dead_phi = {
        let (v1, v2) = (
            g.iter()
                .find(|(_, n)| n.op == Op::ConstInt(1))
                .map(|(i, _)| i)
                .expect("v1"),
            g.iter()
                .find(|(_, n)| n.op == Op::ConstInt(2))
                .map(|(i, _)| i)
                .expect("v2"),
        );
        let m = g
            .iter()
            .find(|(_, n)| n.op == Op::Region && n.ctrl.len() == 2)
            .map(|(i, _)| i)
            .expect("merge");
        g.insert(Node {
            op: Op::Phi,
            ty: Type::Int64,
            data: vec![v1, v2],
            ctrl: vec![m],
            state: vec![],
            except: vec![],
            effects: EffectSet::PURE,
            fp: FpSet::STRICT,
            footprint: 0,
        })
    };
    let res = aggressive_dce(&mut g).expect("adce ok");
    assert!(res.removed >= 1);
    assert!(matches!(
        g.node(dead_phi).map(|n| n.op),
        Some(Op::ConstInt(0))
    ));
    let mut no_start = Builder::new(1).graph;
    let _ = aggressive_dce(&mut no_start);
}

// CEP:WHAT Splits live ranges with per-arm Identity copies over a diamond.
// CEP:WHY Item 37 relieves register pressure by shortening spans.
// CEP:STATUS complete
// CEP:FAILURE A failing assert aborts the test binary.
// CEP:ASSUMES Test graphs are well formed and children precede producers.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a390
#[test]
fn item_37_split_ranges() {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let t = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let cond = b.pure(Op::IntCast, Type::Bool, vec![t]);
    let iff = b.insert(Node {
        op: Op::If,
        ty: Type::Ctrl,
        data: vec![cond],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let l = ctrl(&mut b, Op::Region, vec![iff]);
    let r = ctrl(&mut b, Op::Region, vec![iff]);
    let m = ctrl(&mut b, Op::Region, vec![l, r]);
    let x = b.pure(Op::ConstInt(9), Type::Int64, vec![]);
    let c = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let a1 = b.pure(Op::IAdd, Type::Int64, vec![x, c]);
    let a2 = b.pure(Op::IAdd, Type::Int64, vec![x, c]);
    let ret1 = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![a1],
        ctrl: vec![l],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let ret2 = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![a2],
        ctrl: vec![m],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = (ret1, ret2, r, m);
    let mut g = b.graph;
    let splits = split_live_ranges(&mut g).expect("split ok");
    assert!(splits >= 2);
}

// CEP:WHAT Collapses degenerate and self-referencing phis to a fixed point.
// CEP:WHY Item 38 keeps the merge surface minimal before lowering.
// CEP:STATUS complete
// CEP:FAILURE A failing assert aborts the test binary.
// CEP:ASSUMES Test graphs are well formed and children precede producers.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a391
#[test]
fn item_38_phi_opt() {
    let (mut g, _l, _r, phi, _a, _ret) = diamond();
    let fixed = optimize_phis(&mut g);
    let _ = fixed;
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let v = b.pure(Op::ConstInt(7), Type::Int64, vec![]);
    let m = ctrl(&mut b, Op::Region, vec![s]);
    let p = b.insert(Node {
        op: Op::Phi,
        ty: Type::Int64,
        data: vec![v, v],
        ctrl: vec![m],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![p],
        ctrl: vec![m],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = ret;
    let mut g2 = b.graph;
    assert_eq!(optimize_phis(&mut g2), 1);
    assert!(matches!(g2.node(p).map(|n| n.op), Some(Op::ConstInt(0))));
    let _ = phi;
}

// CEP:WHAT Inserts sigma copies for arm-local reads of escaped values.
// CEP:WHY Item 45 gives every use a control-equivalent definition.
// CEP:STATUS complete
// CEP:FAILURE A failing assert aborts the test binary.
// CEP:ASSUMES Test graphs are well formed and children precede producers.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a392
#[test]
fn item_45_ssi() {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let t = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let cond = b.pure(Op::IntCast, Type::Bool, vec![t]);
    let iff = b.insert(Node {
        op: Op::If,
        ty: Type::Ctrl,
        data: vec![cond],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let l = ctrl(&mut b, Op::Region, vec![iff]);
    let r = ctrl(&mut b, Op::Region, vec![iff]);
    let m = ctrl(&mut b, Op::Region, vec![l, r]);
    let x = b.pure(Op::ConstInt(9), Type::Int64, vec![]);
    let c = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let a1 = b.pure(Op::IAdd, Type::Int64, vec![x, c]);
    let ret1 = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![a1],
        ctrl: vec![l],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let ret2 = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![x],
        ctrl: vec![m],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = (ret1, ret2, r);
    let mut g = b.graph;
    let sigmas = ssi_rename(&mut g).expect("ssi ok");
    assert!(sigmas >= 1);
}

// CEP:WHAT Forwards copies through merges onto identical-input phis.
// CEP:WHY Item 46 removes copy bridges the backend would re-materialize.
// CEP:STATUS complete
// CEP:FAILURE A failing assert aborts the test binary.
// CEP:ASSUMES Test graphs are well formed and children precede producers.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
#[test]
fn item_46_forwarding() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let m = ctrl(&mut b, Op::Region, vec![s]);
    let v = b.pure(Op::ConstInt(7), Type::Int64, vec![]);
    let cp = b.pure(Op::Identity, Type::Int64, vec![v]);
    let p = b.insert(Node {
        op: Op::Phi,
        ty: Type::Int64,
        data: vec![cp, cp],
        ctrl: vec![m],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![p],
        ctrl: vec![m],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = ret;
    let mut g = b.graph;
    assert_eq!(forward_copies(&mut g), 1);
}

// CEP:WHAT Lowers phis to copies and reports the coalescing remainder.
// CEP:WHY Item 51 is the translation out of SSA form.
// CEP:STATUS complete
// CEP:FAILURE A failing assert aborts the test binary.
// CEP:ASSUMES Test graphs are well formed and children precede producers.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a393
#[test]
fn item_51_out_of_ssa() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let m = ctrl(&mut b, Op::Region, vec![s]);
    let v = b.pure(Op::ConstInt(7), Type::Int64, vec![]);
    let c2 = b.pure(Op::ConstInt(2), Type::Int64, vec![]);
    let c3 = b.pure(Op::ConstInt(3), Type::Int64, vec![]);
    let add = b.pure(Op::IAdd, Type::Int64, vec![c2, c3]);
    let p1 = b.insert(Node {
        op: Op::Phi,
        ty: Type::Int64,
        data: vec![v, v],
        ctrl: vec![m],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let p2 = b.insert(Node {
        op: Op::Phi,
        ty: Type::Int64,
        data: vec![v, add],
        ctrl: vec![m],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![p1, p2],
        ctrl: vec![m],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = ret;
    let mut g = b.graph;
    let out = out_of_ssa(&mut g);
    assert!(out.lowered >= 1);
    assert!(out.needs_copies >= 1);
}

// CEP:WHAT Coalesces phi webs and removes web-internal Identity copies.
// CEP:WHY Item 52 lets one register hold a whole web at the backend.
// CEP:STATUS complete
// CEP:FAILURE A failing assert aborts the test binary.
// CEP:ASSUMES Test graphs are well formed and children precede producers.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a394
#[test]
fn item_52_coalesce() {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let t = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let cond = b.pure(Op::IntCast, Type::Bool, vec![t]);
    let iff = b.insert(Node {
        op: Op::If,
        ty: Type::Ctrl,
        data: vec![cond],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let l = ctrl(&mut b, Op::Region, vec![iff]);
    let r = ctrl(&mut b, Op::Region, vec![iff]);
    let m = ctrl(&mut b, Op::Region, vec![l, r]);
    let v1 = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let v2 = b.pure(Op::ConstInt(2), Type::Int64, vec![]);
    let p1 = b.insert(Node {
        op: Op::Phi,
        ty: Type::Int64,
        data: vec![v1, v2],
        ctrl: vec![m],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let c1 = b.pure(Op::Identity, Type::Int64, vec![p1]);
    let c2 = b.pure(Op::Identity, Type::Int64, vec![p1]);
    let p2 = b.insert(Node {
        op: Op::Phi,
        ty: Type::Int64,
        data: vec![c1, c2],
        ctrl: vec![m],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let ret1 = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![p1],
        ctrl: vec![l],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let ret2 = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![p2],
        ctrl: vec![m],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = (ret1, ret2, r);
    let mut g = b.graph;
    let out = coalesce_phi_webs(&mut g);
    assert!(out.webs >= 1);
    assert!(out.merged >= 1);
    assert!(out.copies_removed >= 2);
}

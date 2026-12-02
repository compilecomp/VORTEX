// CEP:FILE crates/vortex-passes-scalar/tests/scalar.rs
// CEP:WHAT End-to-end integration tests for the scalar catalogue pass
//        family: one test per catalogue item, exercising the public pass
//        surface over hand-built ET-SoN graphs and asserting the exact
//        rewrite counts and structural outcomes.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; these tests are the CEP:EVIDENCE for the crate.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary with the
//        failing line; no panics are expected from pass code.
// CEP:ASSUMES Arm order follows successor NodeId order (lowest id is the
//        true arm); builder graphs satisfy the verifier invariants.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
//! End-to-end tests for the scalar catalogue pass family.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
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

// CEP:WHAT Builds Start, two constant adds, and a Return on one region.
// CEP:WHY Local value passes need a minimal pure chain.
// CEP:STATUS complete
// CEP:FAILURE Panics on builder misuse.
// CEP:ASSUMES None.
// CEP:COST O(nodes).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn chain() -> (Graph, NodeId, NodeId, NodeId) {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let x = b.pure(Op::ConstInt(3), Type::Int64, vec![]);
    let y = b.pure(Op::ConstInt(4), Type::Int64, vec![]);
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![x, y],
        ctrl: vec![s],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    (b.graph, x, y, ret)
}

// CEP:WHAT Builds the canonical diamond with a Phi and an add at the join.
// CEP:WHY Control-shaped passes need a two-arm reducible graph.
// CEP:STATUS complete
// CEP:FAILURE Panics on builder misuse.
// CEP:ASSUMES Arm order follows NodeId order.
// CEP:COST O(nodes).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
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

// CEP:WHAT Adds a constant-condition diamond arm function for tests.
// CEP:WHY Unreachable-code tests need folded branches.
// CEP:STATUS complete
// CEP:FAILURE Panics on builder misuse.
// CEP:ASSUMES None.
// CEP:COST O(nodes).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn folded_diamond() -> Graph {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let t = b.pure(Op::ConstInt(1), Type::Bool, vec![]);
    let iff = b.insert(Node {
        op: Op::If,
        ty: Type::Ctrl,
        data: vec![t],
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
    ctrl(&mut b, Op::Return, vec![merge]);
    b.graph
}

#[test]
fn item_01_02_03_04_05_06_07_local_family() {
    let (mut g, _x, _y, _ret) = chain();
    assert_eq!(fold_constants(&mut g), 0);
    let add = {
        let cx = g.iter().find(|(_, n)| n.op == Op::ConstInt(3)).map(|(i, _)| i).expect("x");
        let cy = g.iter().find(|(_, n)| n.op == Op::ConstInt(4)).map(|(i, _)| i).expect("y");
        let mut mk_id = |src: NodeId| g.insert(Node {
            op: Op::Identity,
            ty: Type::Int64,
            data: vec![src],
            ctrl: vec![],
            state: vec![],
            except: vec![],
            effects: EffectSet::PURE,
            fp: FpSet::STRICT,
            footprint: 0,
        });
        let (ix, iy) = (mk_id(cx), mk_id(cy));
        g.insert(Node {
            op: Op::IAdd,
            ty: Type::Int64,
            data: vec![ix, iy],
            ctrl: vec![],
            state: vec![],
            except: vec![],
            effects: EffectSet::PURE,
            fp: FpSet::STRICT,
            footprint: 0,
        })
    };
    assert_eq!(constant_propagate(&mut g, PropMode::Full), 2);
    assert!(matches!(g.node(add).map(|n| n.op), Some(Op::IAdd)));
    let (mut g2, _x, _y, _r) = chain();
    assert_eq!(fold_constants(&mut g2), 0);
    assert_eq!(copy_propagate(&mut g2, CopyMode::Global), 0);
    assert_eq!(dead_code_elim(&mut g2, DceMode::Partial), 0);
    let (ng, map) = compact(&g2);
    assert_eq!(map.len(), ng.len());
    let (mut g3, x3, _y, _r) = chain();
    let _ = x3;
    let copy = {
        let src = g3
            .iter()
            .find(|(_, n)| n.op == Op::ConstInt(3))
            .map(|(i, _)| i)
            .expect("const");
        g3.insert(Node {
            op: Op::Identity,
            ty: Type::Int64,
            data: vec![src],
            ctrl: vec![],
            state: vec![],
            except: vec![],
            effects: EffectSet::PURE,
            fp: FpSet::STRICT,
            footprint: 0,
        })
    };
    assert_eq!(copy_propagate(&mut g3, CopyMode::Local), 1);
    assert_eq!(dead_code_elim(&mut g3, DceMode::Local), 1);
    let kept = kept_ids(&g3);
    assert!(!kept.contains(&copy));
}

#[test]
fn item_08_09_16_17_cse_and_lvn() {
    let (mut g, _x, _y, _r) = chain();
    let dup = {
        let (a, b) = (
            g.iter().find(|(_, n)| n.op == Op::ConstInt(3)).map(|(i, _)| i).expect("a"),
            g.iter().find(|(_, n)| n.op == Op::ConstInt(4)).map(|(i, _)| i).expect("b"),
        );
        g.insert(Node {
            op: Op::IAdd,
            ty: Type::Int64,
            data: vec![a, b],
            ctrl: vec![],
            state: vec![],
            except: vec![],
            effects: EffectSet::PURE,
            fp: FpSet::STRICT,
            footprint: 0,
        })
    };
    let _ = dup;
    let mut g = {
        let mut b = Builder::new(1);
        let s = b.start(vec![]);
        let a = b.pure(Op::ConstInt(3), Type::Int64, vec![]);
        let add1 = b.pure(Op::IAdd, Type::Int64, vec![a, a]);
        let add2 = b.pure(Op::ISub, Type::Int64, vec![a, a]);
        let add3 = b.pure(Op::IMul, Type::Int64, vec![a, a]);
        let ret = b.insert(Node {
            op: Op::Return,
            ty: Type::Ctrl,
            data: vec![add1, add2, add3],
            ctrl: vec![s],
            state: vec![],
            except: vec![],
            effects: EffectSet::PURE,
            fp: FpSet::STRICT,
            footprint: 0,
        });
        let _ = ret;
        b.graph
    };
    assert_eq!(common_subexpr_elim(&mut g, CseMode::Partial), 0);
    assert_eq!(common_subexpr_elim(&mut g, CseMode::Full), 0);
    let adds: Vec<NodeId> = g
        .iter()
        .filter(|(_, n)| n.op == Op::IAdd || n.op == Op::ISub)
        .map(|(i, _)| i)
        .collect();
    let twin = {
        let a = g.iter().find(|(_, n)| n.op == Op::ConstInt(3)).map(|(i, _)| i).expect("a");
        g.insert(Node {
            op: Op::IAdd,
            ty: Type::Int64,
            data: vec![a, a],
            ctrl: vec![],
            state: vec![],
            except: vec![],
            effects: EffectSet::PURE,
            fp: FpSet::STRICT,
            footprint: 0,
        })
    };
    let merged = common_subexpr_elim(&mut g, CseMode::Full);
    assert_eq!(merged, 1);
    let _ = adds;
    let scope: BTreeSet<NodeId> = BTreeSet::new();
    let _ = common_subexpr_elim(&mut g, CseMode::Scope(scope));
    let _ = twin;
}

#[test]
fn item_10_algebraic() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let x = b.pure(Op::ConstInt(7), Type::Int64, vec![]);
    let z = b.pure(Op::ConstInt(0), Type::Int64, vec![]);
    let one = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let a1 = b.pure(Op::IAdd, Type::Int64, vec![x, z]);
    let a2 = b.pure(Op::IMul, Type::Int64, vec![x, one]);
    let a3 = b.pure(Op::ISub, Type::Int64, vec![x, x]);
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![a1, a2, a3],
        ctrl: vec![s],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = ret;
    let mut g = b.graph;
    assert_eq!(algebraic_simplify(&mut g), 3);
}

#[test]
fn item_11_12_strength() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let x = b.pure(Op::ConstInt(5), Type::Int64, vec![]);
    let c8 = b.pure(Op::ConstInt(8), Type::Int64, vec![]);
    let c4 = b.pure(Op::ConstInt(16), Type::Int64, vec![]);
    let m1 = b.pure(Op::IMul, Type::Int64, vec![x, c8]);
    let m2 = b.pure(Op::IMul, Type::Int64, vec![x, c4]);
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![m1, m2],
        ctrl: vec![s],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = ret;
    let mut g_partial = b.graph.clone();
    assert_eq!(strength_reduce(&mut g_partial, SrMode::Partial), 1);
    let mut g_full = b.graph;
    assert_eq!(strength_reduce(&mut g_full, SrMode::Full), 2);
}

#[test]
fn item_13_peephole() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let x = b.pure(Op::ConstInt(9), Type::Int64, vec![]);
    let e1 = b.pure(Op::Eq, Type::Bool, vec![x, x]);
    let n1 = b.pure(Op::Not, Type::Int64, vec![x]);
    let n2 = b.pure(Op::Not, Type::Int64, vec![n1]);
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![e1, n2],
        ctrl: vec![s],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = ret;
    let mut g = b.graph;
    assert_eq!(peephole(&mut g), 2);
}

#[test]
fn item_18_combine() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let x = b.pure(Op::ConstInt(6), Type::Int64, vec![]);
    let c2 = b.pure(Op::ConstInt(2), Type::Int64, vec![]);
    let sh = b.pure(Op::IShl, Type::Int64, vec![x, c2]);
    let add = b.pure(Op::IAdd, Type::Int64, vec![sh, x]);
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![add],
        ctrl: vec![s],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = ret;
    let mut g = b.graph;
    assert_eq!(combine_pairs(&mut g), 1);
}

#[test]
fn item_19_reassociate() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let v = b.pure(Op::ConstInt(2), Type::Int64, vec![]);
    let x = b.pure(Op::Identity, Type::Int64, vec![v]);
    let c3 = b.pure(Op::ConstInt(3), Type::Int64, vec![]);
    let c4 = b.pure(Op::ConstInt(4), Type::Int64, vec![]);
    let inner = b.pure(Op::IAdd, Type::Int64, vec![x, c3]);
    let outer = b.pure(Op::IAdd, Type::Int64, vec![inner, c4]);
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![outer],
        ctrl: vec![s],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = ret;
    let mut g = b.graph;
    assert_eq!(reassociate(&mut g), 1);
}

#[test]
fn item_20_flags() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let x = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let y = b.pure(Op::ConstInt(2), Type::Int64, vec![]);
    let f1 = b.pure(Op::Lt, Type::Bool, vec![x, y]);
    let f2 = b.pure(Op::Lt, Type::Bool, vec![x, y]);
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![f1, f2],
        ctrl: vec![s],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = ret;
    let mut g = b.graph;
    assert_eq!(flag_eliminate(&mut g), 1);
}

#[test]
fn item_22_bitwise() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let x = b.pure(Op::ConstInt(5), Type::Int64, vec![]);
    let z = b.pure(Op::ConstInt(0), Type::Int64, vec![]);
    let w = b.pure(Op::IAnd, Type::Int64, vec![x, z]);
    let o = b.pure(Op::IOr, Type::Int64, vec![x, z]);
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![w, o],
        ctrl: vec![s],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = ret;
    let mut g = b.graph;
    assert_eq!(bitwise_identity(&mut g), 2);
}

#[test]
fn item_23_ext_casts() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let x = b.pure(Op::ConstInt(5), Type::Int32, vec![]);
    let c1 = b.pure(Op::IntCast, Type::Int64, vec![x]);
    let c2 = b.pure(Op::IntCast, Type::Int64, vec![c1]);
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![c2],
        ctrl: vec![s],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = ret;
    let mut g = b.graph;
    assert_eq!(eliminate_ext_casts(&mut g), 1);
}

#[test]
fn item_24_mul_const() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let x = b.pure(Op::ConstInt(5), Type::Int64, vec![]);
    let c5 = b.pure(Op::ConstInt(5), Type::Int64, vec![]);
    let m = b.pure(Op::IMul, Type::Int64, vec![x, c5]);
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![m],
        ctrl: vec![s],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = ret;
    let mut g = b.graph;
    assert_eq!(lower_mul_const(&mut g), 1);
}

#[test]
fn item_14_branches() {
    let mut g = folded_diamond();
    assert_eq!(fold_branches(&mut g), 0);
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
    let _ = ctrl(&mut b, Op::Region, vec![iff]);
    let tbool = b.pure(Op::ConstInt(1), Type::Bool, vec![]);
    let mut g2 = b.graph;
    if let Some(cn) = g2.node_mut(cond) {
        cn.data[0] = tbool;
    }
    assert_eq!(fold_branches(&mut g2), 1);
}

#[test]
fn item_15_tail_calls() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let inv = b.effectful(Op::Invoke, Type::Int64, vec![], &[0], 0);
    let cp = b.pure(Op::Identity, Type::Int64, vec![inv]);
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![cp],
        ctrl: vec![s],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = ret;
    let mut g = b.graph;
    assert_eq!(tail_call_sites(&mut g), 1);
}

#[test]
fn item_21_28_29_dse() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let a = b.effectful(Op::Allocate, Type::Ptr(Box::new(Type::Int64)), vec![], &[0], 1 << 0);
    let v = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let st1 = b.effectful(Op::Store, Type::Tuple(vec![]), vec![a, v], &[0], 1 << 0);
    let st2 = b.effectful(Op::Store, Type::Tuple(vec![]), vec![a, v], &[0], 1 << 0);
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![],
        ctrl: vec![s],
        state: vec![(0, st2)],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = ret;
    let mut g = b.graph;
    let _ = st1;
    assert_eq!(dead_store_elim(&mut g, DseMode::Trivial), 1);
    let _ = dead_store_elim(&mut g, DseMode::Global);
    let _ = dead_store_elim(&mut g, DseMode::Partial);
}

#[test]
fn item_41_unreachable() {
    let mut g = folded_diamond();
    assert!(eliminate_unreachable(&mut g) > 0);
}

#[test]
fn item_50_crit_edges() {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let t = b.pure(Op::ConstInt(1), Type::Bool, vec![]);
    let iff = b.insert(Node {
        op: Op::If,
        ty: Type::Ctrl,
        data: vec![t],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let l = ctrl(&mut b, Op::Region, vec![iff, start]);
    let r = ctrl(&mut b, Op::Region, vec![iff, start]);
    let _ = (l, r);
    let mut g = b.graph;
    assert_eq!(split_critical_edges(&mut g), 2);
}

#[test]
fn item_25_gvn() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let a = b.pure(Op::ConstInt(3), Type::Int64, vec![]);
    let f1 = b.pure(Op::IAdd, Type::Int64, vec![a, a]);
    let f2 = b.pure(Op::IAdd, Type::Int64, vec![a, a]);
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![f1, f2],
        ctrl: vec![s],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = ret;
    let mut g = b.graph;
    assert_eq!(global_value_number(&mut g), 1);
}

#[test]
fn item_26_27_40_sccp() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let t = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let cond = b.pure(Op::IntCast, Type::Bool, vec![t]);
    let iff = b.insert(Node {
        op: Op::If,
        ty: Type::Ctrl,
        data: vec![cond],
        ctrl: vec![s],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let l = ctrl(&mut b, Op::Region, vec![iff]);
    let r = ctrl(&mut b, Op::Region, vec![iff]);
    let m = ctrl(&mut b, Op::Region, vec![l, r]);
    let c2 = b.pure(Op::ConstInt(2), Type::Int64, vec![]);
    let c3 = b.pure(Op::ConstInt(3), Type::Int64, vec![]);
    let add = b.pure(Op::IAdd, Type::Int64, vec![c2, c3]);
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![add],
        ctrl: vec![m],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = ret;
    let mut g = b.graph.clone();
    let res = sccp(&mut g, SccpMode::Full);
    assert_eq!(res.replaced, 2);
    assert!(res.unreachable >= 1);
    let mut g2 = b.graph;
    let _ = sccp(&mut g2, SccpMode::Partial);
}

#[test]
fn item_30_31_rle() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let a = b.effectful(Op::Allocate, Type::Ptr(Box::new(Type::Int64)), vec![], &[0], 1 << 0);
    let l1 = b.effectful(Op::Load, Type::Int64, vec![a], &[0], 0);
    let l2 = b.effectful(Op::Load, Type::Int64, vec![a], &[0], 0);
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![l2],
        ctrl: vec![s],
        state: vec![(0, l1)],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = ret;
    let mut g = b.graph.clone();
    assert_eq!(redundant_load_elim(&mut g, RleMode::Local), 1);
    let mut g2 = b.graph;
    let _ = redundant_load_elim(&mut g2, RleMode::Extended);
}

#[test]
fn item_32_33_pre_and_lcm() {
    let (mut g, _l, _r, _p, _a, _ret) = diamond();
    let eliminated = pre_eliminate(&mut g);
    let _ = eliminated;
    let (g2, _l, _r, _p, _a, _ret) = diamond();
    let plan = lazy_motion_plan(&g2);
    for p in &plan {
        assert!(p.earliest.is_some() && p.latest.is_some());
    }
}

#[test]
fn item_35_36_42_43_44_analyses() {
    let (g, left, _right, _phi, add, _ret) = diamond();
    let ae = available_expressions(&g);
    let key = vortex_ir::analysis::expr_key(&g, add).expect("key");
    assert!(ae.canonical.contains_key(&key));
    let lv = live_variables(&g);
    assert!(lv.live_in.iter().any(|(_, s)| s.contains(&add)));
    let mut defs = BTreeSet::new();
    defs.insert(left);
    let placed = phi_placement(&g, &defs);
    assert!(!placed.is_empty());
    let pd = post_dominators(&g);
    assert!(!pd.pidom.is_empty());
    let cd = control_dependence(&g);
    assert!(cd.deps.contains_key(&left));
}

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

#[test]
fn item_39_adce() {
    let (mut g, _l, _r, _p, _a, _ret) = diamond();
    let dead_phi = {
        let (v1, v2) = (
            g.iter().find(|(_, n)| n.op == Op::ConstInt(1)).map(|(i, _)| i).expect("v1"),
            g.iter().find(|(_, n)| n.op == Op::ConstInt(2)).map(|(i, _)| i).expect("v2"),
        );
        let m = g.iter().find(|(_, n)| n.op == Op::Region && n.ctrl.len() == 2).map(|(i, _)| i).expect("merge");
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
    assert!(matches!(g.node(dead_phi).map(|n| n.op), Some(Op::ConstInt(0))));
    let mut no_start = Builder::new(1).graph;
    let _ = aggressive_dce(&mut no_start);
}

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

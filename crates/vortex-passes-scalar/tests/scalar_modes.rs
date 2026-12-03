// CEP:FILE crates/vortex-passes-scalar/tests/scalar_modes.rs
// CEP:WHAT End-to-end tests for the scalar mode gates and dominance
//        regressions: PropMode::Partial, CopyMode::Partial, DceMode::
//        Partial, the CSE Partial opcode gate, the PRE and partial-motion
//        dominance refusals over arm-local leaders, the DSE Partial
//        both-chains StatePhi shape, the combine_pairs ~(0-x)^-1 value
//        sweep, and the cast-chain gate. Live in their own atomic file
//        (62.5.1).
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; these tests are the CEP:EVIDENCE for the fixed mode
//        gates.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary with the
//        failing line; no panics are expected from pass code.
// CEP:ASSUMES Arm order follows successor NodeId order (lowest id is the
//        true arm); builder graphs satisfy the verifier invariants.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
//! End-to-end tests for the scalar mode gates and dominance regressions.

#![forbid(unsafe_code)]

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
// CEP:ID: JIT-a148s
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

// ---- mode gates (items 3, 5, 7, 9; JIT-a148o..r) ----------------------

// CEP:WHAT Exercises: PropMode::Partial directs a constant sitting behind
//        exactly one Identity hop into a binary op. Bug class: the
//        cost-driven subset must still expose the operand for folding
//        without paying a full chain walk.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assert aborts the test binary.
// CEP:ASSUMES Test graphs are well formed and children precede producers.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:ID: JIT-a148o
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
#[test]
fn item_03_partial_propagates_const_through_one_identity_hop() {
    let (mut g, x, y, ret) = chain();
    let copy = g.insert(Node {
        op: Op::Identity,
        ty: Type::Int64,
        data: vec![x],
        ctrl: vec![],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let sub = g.insert(Node {
        op: Op::ISub,
        ty: Type::Int64,
        data: vec![copy, y],
        ctrl: vec![],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    // A one-input Identity is not a binary op: the hop gate must skip it.
    let hop = g.insert(Node {
        op: Op::Identity,
        ty: Type::Int64,
        data: vec![copy],
        ctrl: vec![],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    if let Some(n) = g.node_mut(ret) {
        n.data.push(sub);
    }
    assert_eq!(constant_propagate(&mut g, PropMode::Partial), 1);
    assert_eq!(
        g.node(sub).unwrap().data,
        vec![x, y],
        "the constant lands behind one Identity hop"
    );
    assert_eq!(
        g.node(hop).unwrap().data,
        vec![copy],
        "non-binary consumers keep the hop"
    );
}

// CEP:WHAT Exercises: CopyMode::Partial rewrites copies whose source is
//        a cheap leaf and leaves non-leaf sources untouched.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assert aborts the test binary.
// CEP:ASSUMES Test graphs are well formed and children precede producers.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:ID: JIT-a148p
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
#[test]
fn item_05_partial_rewrites_leaf_source_copies_only() {
    let (mut g, x, y, ret) = chain();
    let leaf_copy = g.insert(Node {
        op: Op::Identity,
        ty: Type::Int64,
        data: vec![x],
        ctrl: vec![],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let use_leaf = g.insert(Node {
        op: Op::ISub,
        ty: Type::Int64,
        data: vec![leaf_copy, y],
        ctrl: vec![],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let heavy = g.insert(Node {
        op: Op::IAdd,
        ty: Type::Int64,
        data: vec![x, y],
        ctrl: vec![],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let heavy_copy = g.insert(Node {
        op: Op::Identity,
        ty: Type::Int64,
        data: vec![heavy],
        ctrl: vec![],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let use_heavy = g.insert(Node {
        op: Op::ISub,
        ty: Type::Int64,
        data: vec![heavy_copy, y],
        ctrl: vec![],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    if let Some(n) = g.node_mut(ret) {
        n.data.extend([use_leaf, use_heavy]);
    }
    assert_eq!(copy_propagate(&mut g, CopyMode::Partial), 1);
    assert_eq!(
        g.node(use_leaf).unwrap().data,
        vec![x, y],
        "the leaf-source copy is rewritten"
    );
    assert_eq!(
        g.node(use_heavy).unwrap().data,
        vec![heavy_copy, y],
        "the non-leaf-source copy keeps its consumer"
    );
    assert_eq!(g.node(heavy_copy).unwrap().op, Op::Identity);
}

// CEP:WHAT Exercises: DceMode::Partial blanks an unconsumed Phi while
//        DceMode::Local leaves it (item 7 is the path-merge subset of
//        DCE). Bug class: the Phi carries the Ctrl node class, so a
//        pure-class-only eligibility check made the Partial mode dead
//        code.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assert aborts the test binary.
// CEP:ASSUMES Test graphs are well formed and children precede producers.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:ID: JIT-a148q
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
#[test]
fn item_07_partial_dce_blanks_unconsumed_phis() {
    let (mut g, _l, _r, phi, add, ret) = diamond();
    if let Some(n) = g.node_mut(ret) {
        n.data = vec![add];
    }
    assert_eq!(
        dead_code_elim(&mut g, DceMode::Local),
        0,
        "Local keeps the phi"
    );
    assert_eq!(g.node(phi).unwrap().op, Op::Phi);
    let (mut g2, _l, _r, phi2, add2, ret2) = diamond();
    if let Some(n) = g2.node_mut(ret2) {
        n.data = vec![add2];
    }
    assert_eq!(
        dead_code_elim(&mut g2, DceMode::Partial),
        1,
        "Partial blanks the unconsumed phi only"
    );
    assert!(is_husk(&g2, phi2), "the phi is an inert husk");
}

// CEP:WHAT Exercises: the CSE Partial opcode gate merges duplicate ISub
//        nodes but leaves duplicate IMul nodes (the cheap-win opcode
//        subset of item 9).
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assert aborts the test binary.
// CEP:ASSUMES Test graphs are well formed and children precede producers.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:ID: JIT-a148r
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
#[test]
fn item_09_partial_cse_opcode_gate() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let a = b.pure(Op::ConstInt(3), Type::Int64, vec![]);
    let sub1 = b.pure(Op::ISub, Type::Int64, vec![a, a]);
    let sub2 = b.pure(Op::ISub, Type::Int64, vec![a, a]);
    let mul1 = b.pure(Op::IMul, Type::Int64, vec![a, a]);
    let mul2 = b.pure(Op::IMul, Type::Int64, vec![a, a]);
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![sub1, sub2, mul1, mul2],
        ctrl: vec![s],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = ret;
    let mut g = b.graph;
    assert_eq!(common_subexpr_elim(&mut g, CseMode::Partial), 1);
    let ret_node = g.node(ret).unwrap();
    assert_eq!(ret_node.data[0], ret_node.data[1], "the ISub twin merged");
    assert_eq!(g.node(ret_node.data[1]).unwrap().op, Op::ISub);
    assert_ne!(ret_node.data[2], ret_node.data[3], "the IMul twin stays");
    assert_eq!(
        g.node(ret_node.data[3]).unwrap().op,
        Op::IMul,
        "IMul is outside the Partial opcode gate"
    );
}

// ---- dominance regressions (items 32 and 34; JIT-a148j, JIT-a148k) ----

// CEP:WHAT Builds the arm-local diamond: two same-key ISub occurrences
//        computed only on the left arm feed the merge Phi, and the merge
//        Return consumes the Phi.
// CEP:WHY The PRE and partial-motion dominance regressions share the
//        shape; anchoring both occurrences on the left arm is what makes
//        the leader arm-local.
// CEP:STATUS complete
// CEP:FAILURE Panics on builder misuse.
// CEP:ASSUMES Arm order follows NodeId order.
// CEP:COST O(nodes).
// CEP:ID: JIT-a148j
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn arm_local_diamond() -> (Graph, NodeId, NodeId, NodeId, NodeId, NodeId, NodeId) {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let c1 = b.pure(Op::ConstInt(7), Type::Int64, vec![]);
    let c2 = b.pure(Op::ConstInt(3), Type::Int64, vec![]);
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
    let sub_a = b.pure(Op::ISub, Type::Int64, vec![c1, c2]);
    if let Some(n) = b.graph.node_mut(sub_a) {
        n.ctrl = vec![left];
    }
    let sub_b = b.pure(Op::ISub, Type::Int64, vec![c1, c2]);
    if let Some(n) = b.graph.node_mut(sub_b) {
        n.ctrl = vec![left];
    }
    let phi = b.insert(Node {
        op: Op::Phi,
        ty: Type::Int64,
        data: vec![sub_a, sub_b],
        ctrl: vec![merge],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![phi],
        ctrl: vec![merge],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    (b.graph, left, right, sub_a, sub_b, phi, ret)
}

// CEP:WHAT Exercises: the PRE dominance gate. Bug class: draining a merge
//        Phi whose leader is computed only on the left arm would make the
//        merge read an arm-local value and break invariant 5
//        schedulability (JIT-a148j).
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assert aborts the test binary.
// CEP:ASSUMES Test graphs are well formed and children precede producers.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:ID: JIT-a148j
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
#[test]
fn item_32_pre_dominance_refuses_arm_local_leader() {
    let (mut g, _l, _r, sub_a, sub_b, phi, ret) = arm_local_diamond();
    assert_eq!(
        pre_eliminate(&mut g),
        0,
        "the arm-local leader must not drain the Phi"
    );
    let phi_node = g.node(phi).unwrap();
    assert_eq!(phi_node.op, Op::Phi, "the Phi stays a Phi");
    assert_eq!(
        phi_node.data,
        vec![sub_a, sub_b],
        "the Phi keeps its inputs"
    );
    assert_eq!(
        g.node(ret).unwrap().data,
        vec![phi],
        "the merge consumer still references the Phi"
    );
}

// CEP:WHAT Exercises: the partial-motion dominance gate with the home
//        raise. Bug class: the representative is pinned on the left arm,
//        so the raised home cannot re-place it and the loser must stay
//        untouched (JIT-a148k).
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assert aborts the test binary.
// CEP:ASSUMES Test graphs are well formed and children precede producers.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:ID: JIT-a148k
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
#[test]
fn item_34_motion_dominance_refuses_pinned_representative() {
    let (mut g, _l, _r, sub_a, sub_b, phi, ret) = arm_local_diamond();
    let out = partial_code_motion(&mut g, 2).expect("motion ok");
    assert_eq!(
        (out.moved, out.removed),
        (0, 0),
        "the pinned arm-local representative admits no merge"
    );
    assert_eq!(g.node(phi).unwrap().data, vec![sub_a, sub_b]);
    assert_eq!(g.node(sub_a).unwrap().op, Op::ISub, "the rep stays intact");
    assert_eq!(
        g.node(sub_b).unwrap().op,
        Op::ISub,
        "the loser stays intact"
    );
    assert_eq!(g.node(ret).unwrap().data, vec![phi]);
}

// ---- DSE Partial both-chains regression (JIT-a148l) -------------------

// CEP:WHAT Exercises: dead_store_elim in the Partial mode over an
//        if/else overwrite shape whose StatePhi heads both overwrite the
//        tracked address and whose merge feeds a Load. Bug class: the
//        both-chains gate must keep the walk's refusal honest — the
//        first store feeds both arm chains (fan-out) and the loaded
//        value is consumed, so nothing may be dropped (JIT-a148l).
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assert aborts the test binary.
// CEP:ASSUMES State chains are threaded manually; region class 0.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:ID: JIT-a148l
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
#[test]
fn item_21_28_29_dse_statephi_both_chains_keep_the_first_store() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let a = b.effectful(
        Op::Allocate,
        Type::Ptr(Box::new(Type::Int64)),
        vec![],
        &[0],
        1 << 0,
    );
    let v1 = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let v2 = b.pure(Op::ConstInt(2), Type::Int64, vec![]);
    let v3 = b.pure(Op::ConstInt(3), Type::Int64, vec![]);
    let st1 = b.effectful(Op::Store, Type::Tuple(vec![]), vec![a, v1], &[0], 1 << 0);
    let st_left = b.effectful(Op::Store, Type::Tuple(vec![]), vec![a, v2], &[0], 1 << 0);
    let st_right = b.effectful(Op::Store, Type::Tuple(vec![]), vec![a, v3], &[0], 1 << 0);
    // The if/else shape: both arm chains start at the first store.
    if let Some(n) = b.graph.node_mut(st_right) {
        n.state = vec![(0, st1)];
    }
    let c1 = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let cond = b.pure(Op::IntCast, Type::Bool, vec![c1]);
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
    let left = ctrl(&mut b, Op::Region, vec![iff]);
    let right = ctrl(&mut b, Op::Region, vec![iff]);
    let merge = ctrl(&mut b, Op::Region, vec![left, right]);
    // The merge's StatePhi names both overwriting arm chains.
    let sph = b.insert(Node {
        op: Op::StatePhi,
        ty: Type::Tuple(vec![]),
        data: vec![],
        ctrl: vec![merge],
        state: vec![(0, st_left), (0, st_right)],
        except: vec![],
        effects: Op::StatePhi.effects(),
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let load = b.effectful(Op::Load, Type::Int64, vec![a], &[0], 1 << 0);
    if let Some(n) = b.graph.node_mut(load) {
        n.state = vec![(0, sph)];
    }
    let seven = b.pure(Op::ConstInt(7), Type::Int64, vec![]);
    let isub = b.pure(Op::ISub, Type::Int64, vec![load, seven]);
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![isub],
        ctrl: vec![merge],
        state: vec![(0, load)],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = ret;
    let mut g = b.graph;
    assert_eq!(
        dead_store_elim(&mut g, DseMode::Partial),
        0,
        "the loaded value is consumed: no store is dead"
    );
    assert_eq!(
        g.node(sph).unwrap().state,
        vec![(0, st_left), (0, st_right)]
    );
    assert_eq!(g.node(load).unwrap().state, vec![(0, sph)]);
    assert_eq!(
        g.node(st1).unwrap().op,
        Op::Store,
        "the first store survives"
    );
    assert_eq!(g.node(st_left).unwrap().op, Op::Store);
    assert_eq!(g.node(st_right).unwrap().op, Op::Store);
    assert_eq!(
        g.node(isub).unwrap().data,
        vec![load, seven],
        "the ISub still reads the loaded value"
    );
}

// ---- combine value sweep and cast-chain gate (JIT-a148m, JIT-a148n) ---

// CEP:WHAT Exercises: combine_pairs' ~(0-x)^-1 rule rewrites the IXor
//        into ISub(x, 1) for the boundary values 0, 1, and i64::MAX, and
//        the two's-complement identity holds for every u8 value. The
//        exhaustive table mirrors scripts/truth_table_neg_xor.py; the
//        earlier x-0 rewrite was a miscompile (JIT-a148d).
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assert aborts the test binary.
// CEP:ASSUMES Wrapping two's-complement integer semantics.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:ID: JIT-a148m
// CEP:EVIDENCE cargo test -p vortex-passes-scalar; scripts/truth_table_neg_xor.py
#[test]
fn item_18_combine_neg_xor_value_sweep() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let mut outers = Vec::new();
    let mut xs = Vec::new();
    let mut vals = Vec::new();
    for v in [0i64, 1, i64::MAX] {
        let x = b.pure(Op::ConstInt(v), Type::Int64, vec![]);
        let zero = b.pure(Op::ConstInt(0), Type::Int64, vec![]);
        let neg = b.pure(Op::ISub, Type::Int64, vec![zero, x]);
        let minus_one = b.pure(Op::ConstInt(-1), Type::Int64, vec![]);
        let outer = b.pure(Op::IXor, Type::Int64, vec![neg, minus_one]);
        outers.push(outer);
        xs.push(x);
        vals.push(v);
    }
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: outers.clone(),
        ctrl: vec![s],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = ret;
    let mut g = b.graph;
    assert_eq!(combine_pairs(&mut g), 3, "every probed value combines once");
    for (i, outer) in outers.iter().enumerate() {
        let n = g.node(*outer).unwrap();
        assert_eq!(n.op, Op::ISub, "the IXor becomes the subtract form");
        assert_eq!(n.data[0], xs[i], "the surviving operand is x");
        let one = g
            .iter()
            .find(|(_, n)| n.op == Op::ConstInt(1))
            .map(|(id, _)| id)
            .expect("the minted one constant");
        assert_eq!(n.data[1], one, "the second operand is the one constant");
        let original = eval_binary(Op::IXor, eval_binary(Op::ISub, 0, vals[i]).unwrap(), -1);
        assert_eq!(
            original,
            eval_binary(Op::ISub, vals[i], 1),
            "the rewrite preserves the value"
        );
    }
    // Exhaustive u8 truth table (mirrors scripts/truth_table_neg_xor.py).
    for x in 0u32..=255u32 {
        let a = (256 - x) % 256;
        assert_eq!(a ^ 0xFF, (x + 255) % 256, "(0-x)^-1 != x-1 at x={x}");
    }
}

// CEP:WHAT Exercises: the cast-chain gate of eliminate_ext_casts. The
//        narrowing chain i64->i8->i64 is refused (the previous collapse
//        fired on the original type alone and dropped the inner
//        truncation, JIT-a148e), while the widening round trip
//        i32->i64->i32 collapses onto the original operand.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assert aborts the test binary.
// CEP:ASSUMES Type equality implies identical width and signedness.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:ID: JIT-a148n
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
#[test]
fn item_23_ext_casts_chain_gate() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let x = b.pure(Op::ConstInt(300), Type::Int64, vec![]);
    let narrow = b.insert(Node {
        op: Op::IntCast,
        ty: Type::Int8,
        data: vec![x],
        ctrl: vec![],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let back = b.insert(Node {
        op: Op::IntCast,
        ty: Type::Int64,
        data: vec![narrow],
        ctrl: vec![],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let y = b.pure(Op::ConstInt(7), Type::Int32, vec![]);
    let widen = b.insert(Node {
        op: Op::IntCast,
        ty: Type::Int64,
        data: vec![y],
        ctrl: vec![],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let back32 = b.insert(Node {
        op: Op::IntCast,
        ty: Type::Int32,
        data: vec![widen],
        ctrl: vec![],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![back, back32],
        ctrl: vec![s],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = ret;
    let mut g = b.graph;
    assert_eq!(
        eliminate_ext_casts(&mut g),
        1,
        "only the widening round trip collapses"
    );
    assert_eq!(
        g.node(back).unwrap().op,
        Op::IntCast,
        "the narrowing chain stays refused"
    );
    assert_eq!(g.node(narrow).unwrap().op, Op::IntCast);
    assert_eq!(
        g.node(back32).unwrap().op,
        Op::Identity,
        "the collapse fires"
    );
    assert_eq!(
        g.node(back32).unwrap().data,
        vec![y],
        "the collapse lands on the original operand"
    );
}

// Scratch probe: what graph shapes does vortex_ir::verify accept?
#![allow(clippy::expect_used, clippy::unwrap_used)]

use vortex_ir::{verify, Builder, EffectSet, FpSet, Node, Op, Type};

// 1. Invoke (footprint 0, no state edges, no ctrl) whose result feeds Return.
#[test]
fn probe_invoke_no_ctrl_result_to_return() {
    let mut b = Builder::new(2);
    let start = b.start(vec![Type::Int64]);
    let callee = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let arg = b.pure(Op::ConstInt(7), Type::Int64, vec![]);
    let call = b.effectful(Op::Invoke, Type::Int64, vec![callee, arg], &[], 0);
    let _ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![call],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let r = verify(&b.graph);
    println!("probe1 invoke->return no ctrl: {r:?}");
}

// 2. Same but Invoke carries a ctrl edge from Start.
#[test]
fn probe_invoke_with_ctrl() {
    let mut b = Builder::new(2);
    let start = b.start(vec![Type::Int64]);
    let callee = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let arg = b.pure(Op::ConstInt(7), Type::Int64, vec![]);
    let mut call = Node {
        op: Op::Invoke,
        ty: Type::Int64,
        data: vec![callee, arg],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: Op::Invoke.effects(),
        fp: FpSet::STRICT,
        footprint: 0,
    };
    let id = b.graph.insert(call.clone());
    call.ctrl = vec![];
    let _ = call;
    let call2 = b.graph.node_mut(id).expect("exists");
    call2.ctrl = vec![start];
    let _ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![id],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let r = verify(&b.graph);
    println!("probe2 invoke with ctrl->return: {r:?}");
}

// 3. Loop shape: Store chain cycling through StatePhi, phi -> back into store.
#[test]
fn probe_state_loop() {
    let mut b = Builder::new(1);
    let start = b.start(vec![Type::Int64]);
    let s1 = b.effectful(Op::Store, Type::Tuple(vec![]), vec![], &[0], 1 << 0);
    let region = b.insert(Node {
        op: Op::Region,
        ty: Type::Ctrl,
        data: vec![],
        ctrl: vec![start, start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let sphi = b.insert(Node {
        op: Op::StatePhi,
        ty: Type::State(0),
        data: vec![],
        ctrl: vec![region],
        state: vec![(0, start), (0, s1)],
        except: vec![],
        effects: Op::StatePhi.effects(),
        fp: FpSet::STRICT,
        footprint: 0,
    });
    // Second store inside loop consuming the StatePhi.
    let n = b.graph.node_mut(s1).expect("exists");
    n.state = vec![(0, sphi)];
    let r = verify(&b.graph);
    println!("probe3 state loop: {r:?}");
}

// 4. Pure Invoke result feeding a Phi: dominance skipped for Phi consumers.
#[test]
fn probe_invoke_to_phi() {
    let mut b = Builder::new(1);
    let start = b.start(vec![Type::Int64]);
    let callee = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let call = b.effectful(Op::Invoke, Type::Int64, vec![callee], &[], 0);
    let region = b.insert(Node {
        op: Op::Region,
        ty: Type::Ctrl,
        data: vec![],
        ctrl: vec![start, start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let phi = b.insert(Node {
        op: Op::Phi,
        ty: Type::Int64,
        data: vec![call, call],
        ctrl: vec![region],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![phi],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let r = verify(&b.graph);
    println!("probe4 invoke->phi->return: {r:?}");
}

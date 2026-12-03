// CEP:FILE crates/vortex-passes-loop/tests/loop_cfg.rs
// CEP:WHAT End-to-end tests for the CFG pass family fixes: jump threading
//        (min_benefit=2 and the self-edge guard), tail duplication
//        (shared-tail cloning and the loop-header exclusion), trace
//        scheduling (the back-edge guard), and branchless select
//        conversion in the Partial mode.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; these tests are the CEP:EVIDENCE for the fixed CFG
//        items and live in their own atomic file (62.5.1).
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary with the
//        failing line; no panics are expected from pass code.
// CEP:ASSUMES Fixtures follow the cfgbase arm convention (lowest
//        projection id = true arm); blocks chain by naming their
//        predecessor block.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:EVIDENCE cargo test -p vortex-passes-loop
//! End-to-end tests for the fixed CFG pass family (items 60-70).

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use vortex_ir::{Builder, EffectSet, FpSet, Node, NodeId, Op, Type};
use vortex_passes_loop::cfg::{
    branchless_selects, jump_threading, tail_duplication, trace_schedule,
};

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

// ---- jump threading (items 60-61, JIT-a148f) -------------------------

// CEP:WHAT Exercises: jump threading with min_benefit=2 threads the
//        documented single-consumer shape. Bug class: the previous
//        equality gate (`consumers != min_benefit`) skipped the
//        single-consumer shape whenever min_benefit was 2 or more
//        (JIT-a148f).
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the cfgbase arm convention.
// CEP:COST O(14 builder/graph steps).
// CEP:ID: JIT-a148f
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn jump_threading_min_benefit_two_threads_the_single_consumer_shape() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let c = pure(&mut b, Op::ConstInt(1), Type::Int64, vec![]);
    let (i1, t1, f1) = mint_if(&mut b, s, c);
    let a1 = ctrl(&mut b, Op::Region, vec![t1]);
    let a0 = ctrl(&mut b, Op::Region, vec![f1]);
    // The inner If hangs off the outer true arm and names the same
    // condition node, so both tests thread in the same direction.
    let (i2, t2, f2) = mint_if(&mut b, a1, c);
    let target = ctrl(&mut b, Op::Region, vec![t2]);
    let r1 = ctrl(&mut b, Op::Return, vec![target]);
    let fallback = ctrl(&mut b, Op::Region, vec![f2]);
    let r2 = ctrl(&mut b, Op::Return, vec![fallback]);
    let _ = (r1, r2, a0);
    let threaded = jump_threading(&mut b.graph, 2);
    assert_eq!(threaded, 1, "the single-consumer target threads once");
    assert_eq!(
        b.graph.node(target).unwrap().ctrl,
        vec![t1],
        "the target now hangs off the outer arm projection"
    );
    assert_eq!(
        b.graph.node(fallback).unwrap().ctrl,
        vec![f2],
        "the inner false arm is untouched"
    );
}

// CEP:WHAT Exercises: the jump-threading self-edge guard. Bug class:
//        threading through the outer If itself would rewire the arm
//        block onto the outer projection, a no-op counted as a rewrite
//        (JIT-a148f).
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the cfgbase arm convention.
// CEP:COST O(6 builder/graph steps).
// CEP:ID: JIT-a148f
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn jump_threading_refuses_the_self_edge() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let c = pure(&mut b, Op::ConstInt(1), Type::Int64, vec![]);
    let (i1, _t1, _f1) = mint_if(&mut b, s, c);
    // The arm block feeds the If again: the inner If is the outer If.
    let arm = ctrl(&mut b, Op::Region, vec![i1]);
    if let Some(n) = b.graph.node_mut(i1) {
        n.ctrl.push(arm);
    }
    let threaded = jump_threading(&mut b.graph, 0);
    assert_eq!(threaded, 0, "the self-edge is refused, not counted");
    assert_eq!(
        b.graph.node(arm).unwrap().ctrl,
        vec![i1],
        "the arm block keeps its own edge"
    );
}

// ---- tail duplication (items 64-65, JIT-a148g) -----------------------

// CEP:WHAT Exercises: tail duplication clones the philess chain into one
//        arm while the shared tail keeps its other predecessor and its
//        own continuation. Bug class: the previous implementation
//        rewired every consumer of the successor onto one empty clone,
//        orphaning the tail (JIT-a148g).
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the cfgbase arm convention.
// CEP:COST O(12 builder/graph steps).
// CEP:ID: JIT-a148g
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn tail_duplication_clones_the_shared_tail_into_one_arm() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let c = pure(&mut b, Op::ConstInt(1), Type::Int64, vec![]);
    let (i1, t1, f1) = mint_if(&mut b, s, c);
    let a = ctrl(&mut b, Op::Region, vec![t1]);
    let bx = ctrl(&mut b, Op::Region, vec![f1]);
    // Content pinned on the false arm makes it unclonable, so exactly
    // one arm duplicates the shared tail.
    let pinned = b.insert(Node {
        op: Op::ConstInt(9),
        ty: Type::Int64,
        data: vec![],
        ctrl: vec![bx],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let tail1 = ctrl(&mut b, Op::Region, vec![a, bx]);
    let tail2 = ctrl(&mut b, Op::Region, vec![tail1]);
    let seven = pure(&mut b, Op::ConstInt(7), Type::Int64, vec![]);
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![seven],
        ctrl: vec![tail2],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = pinned;
    let dup = tail_duplication(&mut b.graph, 4);
    assert_eq!(dup, 1, "exactly the clean arm duplicates");
    let g = &b.graph;
    assert_eq!(
        g.node(tail1).unwrap().ctrl,
        vec![bx],
        "the shared tail keeps its other predecessor"
    );
    assert_eq!(
        g.node(tail2).unwrap().ctrl,
        vec![tail1],
        "the shared tail keeps its own continuation"
    );
    let ret_node = g.node(ret).unwrap();
    assert_eq!(
        ret_node.ctrl.len(),
        2,
        "the stop block gains the clone as an extra predecessor"
    );
    let clone2 = ret_node.ctrl[1];
    assert_eq!(g.node(clone2).unwrap().op, Op::Region);
    let clone1 = g.node(clone2).unwrap().ctrl[0];
    assert_eq!(
        g.node(clone1).unwrap().ctrl,
        vec![a],
        "the clone chain hangs off the arm block"
    );
}

// CEP:WHAT Exercises: tail duplication excludes loop headers from the
//        cloned chain. Bug class: cloning a header would duplicate the
//        back edge and fork the loop (JIT-a148g).
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the cfgbase arm convention.
// CEP:COST O(7 builder/graph steps).
// CEP:ID: JIT-a148g
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn tail_duplication_excludes_loop_headers() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let c = pure(&mut b, Op::ConstInt(1), Type::Int64, vec![]);
    let (i1, _t1, _f1) = mint_if(&mut b, s, c);
    let a = ctrl(&mut b, Op::Region, vec![i1]);
    let l = ctrl(&mut b, Op::Region, vec![a]);
    // h is a loop header: its latch l is dominated by it.
    let h = ctrl(&mut b, Op::Region, vec![a, l]);
    let before = b.graph.len();
    let dup = tail_duplication(&mut b.graph, 4);
    assert_eq!(dup, 0, "the chain through the loop header is skipped");
    assert_eq!(b.graph.len(), before, "nothing is cloned");
    assert_eq!(
        b.graph.node(h).unwrap().ctrl,
        vec![a, l],
        "the header keeps its entry and its back edge"
    );
}

// ---- trace scheduling (items 66-67, JIT-a148h) -----------------------

// CEP:WHAT Exercises: the trace-schedule back-edge guard. Bug class:
//        without the dominance guard the greedy walk closes the loop
//        cycle, revisiting the header (JIT-a148h).
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Frequencies are non-negative; missing entries inherit the
//        owning entry's frequency.
// CEP:COST O(10 builder/graph steps).
// CEP:ID: JIT-a148h
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn trace_schedule_back_edge_guard_keeps_the_header_once() {
    let mut b = Builder::new(1);
    let s = b.start(vec![]);
    let pre = ctrl(&mut b, Op::Region, vec![s]);
    let header = ctrl(&mut b, Op::Region, vec![pre]);
    let one = pure(&mut b, Op::ConstInt(1), Type::Int64, vec![]);
    let (iff, _tp, fp) = mint_if(&mut b, header, one);
    let latch = ctrl(&mut b, Op::Region, vec![iff]);
    if let Some(n) = b.graph.node_mut(header) {
        n.ctrl.push(latch);
    }
    let exitb = ctrl(&mut b, Op::Region, vec![fp]);
    let ret = ctrl(&mut b, Op::Return, vec![exitb]);
    let mut freqs = BTreeMap::new();
    freqs.insert(s, 1);
    freqs.insert(pre, 10);
    freqs.insert(header, 100);
    freqs.insert(iff, 100);
    freqs.insert(latch, 90);
    let (layout, cloned) = trace_schedule(&mut b.graph, &freqs, false);
    assert_eq!(cloned, 0, "no superblocks without the flag");
    assert_eq!(
        layout,
        vec![s, pre, header, iff, latch, exitb, ret],
        "the trace follows the hot path and stops at the latch; \
         unreached blocks follow in id order"
    );
    assert_eq!(
        layout.iter().filter(|blk| **blk == header).count(),
        1,
        "the back edge into the header never closes the trace"
    );
}

// ---- branchless selects (items 69-70, JIT-a148i) ---------------------

// CEP:WHAT Exercises: branchless_selects in the Partial mode husks the
//        select phi to an Identity pass-through and linearizes the
//        diamond; arms with anchored content stay untouched. Bug class:
//        the previous partial gate keyed on the merge being philess,
//        which can never hold because the select phi names the merge,
//        so the variant never fired (JIT-a148i).
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the cfgbase arm convention.
// CEP:COST O(18 builder/graph steps).
// CEP:ID: JIT-a148i
// CEP:EVIDENCE cargo test -p vortex-passes-loop
#[test]
fn branchless_selects_partial_husks_the_select_phi() {
    let build = |pin: bool| -> (
        Builder,
        NodeId,
        NodeId,
        NodeId,
        NodeId,
        NodeId,
        NodeId,
        NodeId,
    ) {
        let mut b = Builder::new(1);
        let s = b.start(vec![]);
        let one = pure(&mut b, Op::ConstInt(1), Type::Int64, vec![]);
        let zero = pure(&mut b, Op::ConstInt(0), Type::Int64, vec![]);
        let cond = pure(&mut b, Op::IntCast, Type::Bool, vec![one]);
        let (iff, tp, fp) = mint_if(&mut b, s, cond);
        let t_arm = ctrl(&mut b, Op::Region, vec![tp]);
        let f_arm = ctrl(&mut b, Op::Region, vec![fp]);
        if pin {
            let _ = b.insert(Node {
                op: Op::ConstInt(9),
                ty: Type::Int64,
                data: vec![],
                ctrl: vec![t_arm],
                state: vec![],
                except: vec![],
                effects: EffectSet::PURE,
                fp: FpSet::STRICT,
                footprint: 0,
            });
        }
        let merge = ctrl(&mut b, Op::Region, vec![t_arm, f_arm]);
        let sel = b.insert(Node {
            op: Op::Phi,
            ty: Type::Int64,
            data: vec![one, zero],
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
            data: vec![sel],
            ctrl: vec![merge],
            state: vec![],
            except: vec![],
            effects: EffectSet::PURE,
            fp: FpSet::STRICT,
            footprint: 0,
        });
        let _ = iff;
        (b, s, cond, t_arm, f_arm, merge, sel, ret)
    };
    // The guarded variant refuses arms with anchored content.
    let (mut b, _s, _cond, t_arm, f_arm, merge, _sel, _ret) = build(true);
    assert_eq!(
        branchless_selects(&mut b.graph, true),
        0,
        "content-bearing arms stay untouched in the Partial mode"
    );
    assert_eq!(
        b.graph.node(merge).unwrap().ctrl,
        vec![t_arm, f_arm],
        "the diamond keeps its shape"
    );
    // The clean select diamond converts.
    let (mut b, s, cond, t_arm, f_arm, merge, sel, ret) = build(false);
    assert_eq!(
        branchless_selects(&mut b.graph, true),
        1,
        "the select diamond converts once"
    );
    let g = &b.graph;
    let sel_node = g.node(sel).unwrap();
    assert_eq!(sel_node.op, Op::Identity, "the select phi is husked");
    assert_eq!(sel_node.data, vec![cond], "the husk passes the condition");
    assert_eq!(
        g.node(ret).unwrap().data,
        vec![cond],
        "the merge consumer reads the condition"
    );
    assert_eq!(
        g.node(merge).unwrap().ctrl,
        vec![s],
        "the merge hangs off the anchor after linearization"
    );
    assert_eq!(
        g.node(t_arm).unwrap().ctrl,
        vec![t_arm],
        "the true arm retires in place"
    );
    assert_eq!(
        g.node(f_arm).unwrap().ctrl,
        vec![f_arm],
        "the false arm retires in place"
    );
}

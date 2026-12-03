//! Regression tests for the four audit fixes in the interprocedural
//! and affine pass family: the absorbing IPCP lattice collapse is
//! covered by the updated catalogue 115 test in tests/ipc.rs; this
//! file holds the VTI phi-merge refusal (JIT-a362), the cross-stride
//! Diophantine solve (JIT-a363 to JIT-a365), and the class-generic
//! scalar replacement gate (JIT-a366).
//!
//! CEP:FILE crates/vortex-passes-ipc/tests/audit_fixes.rs
//! CEP:WHAT Regression tests for the audit fixes: VTI phi merges over
//!        untracked receivers, exact cross-stride dependence
//!        distances, and the class-generic scalar replacement gate.
//! CEP:WHY Each fix is a soundness repair; the regression tests pin
//!        the repaired behavior with a negative case and a positive
//!        control where one exists.
//! CEP:CLASS CEP-1
//! CEP:STATUS complete
//! CEP:FAILURE An assertion failure marks the failing fix; tests
//!        never unwrap, expect, or panic outside assertions.
//! CEP:ASSUMES Fixtures satisfy the crate-root edge conventions and
//!        use one or two region classes.
//! CEP:COST Test-only; runtime cost irrelevant.
//! CEP:EVIDENCE cargo test -p vortex-passes-ipc

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use vortex_ir::{Builder, EffectSet, FpSet, Graph, Node, NodeId, Op, Type};
use vortex_passes_ipc::interprocedural::memory::scalar_replacement;
use vortex_passes_ipc::interprocedural::transform::whole_program_devirt;
use vortex_passes_ipc::interprocedural::{ClassHierarchy, Module, vti_types};
use vortex_passes_ipc::loop_analysis::{dependence_distances, AffineAccess};

fn int() -> Type {
    Type::Int64
}

/// A return node consuming `value` under control of `start`.
fn ret_node(b: &mut Builder, start: NodeId, value: NodeId) -> NodeId {
    b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![value],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    })
}

/// An Invoke node: data[0] is the callee reference, data[1..] the args.
fn invoke(b: &mut Builder, callee: i64, args: &[NodeId]) -> NodeId {
    let mut data = vec![b.pure(Op::ConstInt(callee), int(), vec![])];
    data.extend_from_slice(args);
    b.effectful(Op::Invoke, int(), data, &[], 0)
}

/// The straight-line pure callee `fn add(a, b) = a + b`.
// CEP:WHAT Builds the straight-line pure adder fixture graph.
// CEP:WHY The devirtualization control needs a callee function at index 1.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the builder constructs a total fixture.
// CEP:ASSUMES The callee reference is ConstInt(1), matching the module push order.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn adder_graph() -> Graph {
    let mut b = Builder::new(0);
    let start = b.start(vec![int(), int()]);
    let zero = b.pure(Op::ConstInt(0), int(), vec![]);
    let one = b.pure(Op::ConstInt(1), int(), vec![]);
    let f0 = b.pure(Op::TupleExtract, int(), vec![start, zero]);
    let f1 = b.pure(Op::TupleExtract, int(), vec![start, one]);
    let add = b.pure(Op::IAdd, int(), vec![f0, f1]);
    ret_node(&mut b, start, add);
    b.graph
}

// CEP:WHAT Refuses to devirtualize a phi receiver whose merge saw an
//        untracked input, with a fully tracked phi as positive control.
// CEP:WHY Catalogue 122 must not union over the tracked phi inputs
//        alone: an unknown input makes the receiver unknown, and the
//        whole-program site must stay polymorphic.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES The untracked phi input carries no nominal facts; both
//        fixtures use one region class.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:ID: JIT-a362
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
#[test]
fn whole_program_devirt_refuses_untracked_phi_receiver() {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let alloc = b.effectful(Op::Allocate, Type::Nominal(7), vec![], &[0], 1);
    let unk = b.pure(Op::ConstInt(0), int(), vec![]);
    let phi = b.insert(Node {
        op: Op::Phi,
        ty: Type::Nominal(7),
        data: vec![alloc, unk],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let call = invoke(&mut b, 9, &[phi]);
    ret_node(&mut b, start, call);
    let site = b
        .graph
        .iter()
        .find(|(_, n)| n.op == Op::Invoke)
        .map(|(id, _)| id);
    let mut m = Module::new();
    m.push("dispatch", b.graph, true);
    m.push("impl", adder_graph(), false);
    let mut hier = ClassHierarchy::default();
    hier.method_owner.insert((7, 1), 1);
    let mut allocated = BTreeSet::new();
    allocated.insert(7u32);
    let mut method_of = BTreeMap::new();
    let mut vti: BTreeMap<usize, BTreeMap<NodeId, BTreeSet<u32>>> = BTreeMap::new();
    assert!(site.is_some(), "fixture lacks a call site");
    let Some(sn) = site else {
        return;
    };
    method_of.insert(sn, 1u32);
    vti.insert(0usize, vti_types(&m.funcs[0].graph));
    let stats = whole_program_devirt(&mut m, &hier, &allocated, &method_of, &vti);
    assert_eq!(
        stats.devirtualized, 0,
        "an untracked phi input must keep the site polymorphic"
    );
    assert_eq!(stats.polymorphic_kept, 1);
    // Positive control: both phi inputs tracked in class 7 gives one
    // whole-program target and a real devirtualization.
    let mut b2 = Builder::new(1);
    let start2 = b2.start(vec![]);
    let a1 = b2.effectful(Op::Allocate, Type::Nominal(7), vec![], &[0], 1);
    let a2 = b2.effectful(Op::Allocate, Type::Nominal(7), vec![], &[0], 1);
    let phi2 = b2.insert(Node {
        op: Op::Phi,
        ty: Type::Nominal(7),
        data: vec![a1, a2],
        ctrl: vec![start2],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let call2 = invoke(&mut b2, 9, &[phi2]);
    ret_node(&mut b2, start2, call2);
    let site2 = b2
        .graph
        .iter()
        .find(|(_, n)| n.op == Op::Invoke)
        .map(|(id, _)| id);
    let mut m2 = Module::new();
    m2.push("dispatch", b2.graph, true);
    m2.push("impl", adder_graph(), false);
    let mut method_of2 = BTreeMap::new();
    let mut vti2: BTreeMap<usize, BTreeMap<NodeId, BTreeSet<u32>>> = BTreeMap::new();
    assert!(site2.is_some(), "control fixture lacks a call site");
    let Some(sn2) = site2 else {
        return;
    };
    method_of2.insert(sn2, 1u32);
    vti2.insert(0usize, vti_types(&m2.funcs[0].graph));
    let stats2 = whole_program_devirt(&mut m2, &hier, &allocated, &method_of2, &vti2);
    assert_eq!(
        stats2.devirtualized, 1,
        "a fully tracked phi receiver devirtualizes"
    );
    assert_eq!(stats2.polymorphic_kept, 0);
}

// CEP:WHAT Finds the real cross-stride dependence for unequal strides
//        through the extended-gcd solve.
// CEP:WHY Catalogue 111 must see the dependence 2i+1 == 3j that the
//        audited fixed-j solver missed.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES The unique in-range solution (i, j) = (1, 1) gives the
//        uniform distance 0.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:ID: JIT-a363
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
#[test]
fn cross_stride_dependence_exists_with_unequal_strides() {
    let a = AffineAccess {
        node: NodeId(1),
        base: NodeId(9),
        stride: 2,
        offset: 1,
        is_write: true,
    };
    let b = AffineAccess {
        node: NodeId(2),
        base: NodeId(9),
        stride: 3,
        offset: 0,
        is_write: true,
    };
    let deps = dependence_distances(&[a, b], Some(4));
    assert_eq!(deps.len(), 3, "two self-pairs plus the cross pair");
    assert_eq!(deps[1].from.node, NodeId(1));
    assert_eq!(deps[1].to.node, NodeId(2));
    assert_eq!(
        deps[1].distance,
        Some(0),
        "2i+1 == 3j has the unique in-range solution i == j == 1"
    );
}

// CEP:WHAT Reports no dependence when the stride gcd does not divide
//        the offset delta, cross-stride and same-stride alike.
// CEP:WHY Catalogue 111 must not fabricate dependences: 2i == 4j+1 has
//        no integer solution, and neither does 2(i-j) == 1.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Only the two self-pairs survive both filters.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:ID: JIT-a364
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
#[test]
fn cross_stride_gcd_nondivisibility_means_no_dependence() {
    let a = AffineAccess {
        node: NodeId(1),
        base: NodeId(9),
        stride: 2,
        offset: 0,
        is_write: true,
    };
    let b = AffineAccess {
        node: NodeId(2),
        base: NodeId(9),
        stride: 4,
        offset: 1,
        is_write: true,
    };
    let deps = dependence_distances(&[a, b], Some(8));
    assert_eq!(
        deps.len(),
        2,
        "only the self-pairs: gcd(2,4) does not divide 1"
    );
    assert!(deps.iter().all(|d| d.from.node == d.to.node));
    // Same-stride non-divisible deltas are no-dependence too: the
    // audited code reported a phantom non-uniform distance there.
    let c = AffineAccess {
        node: NodeId(1),
        base: NodeId(9),
        stride: 2,
        offset: 0,
        is_write: true,
    };
    let d = AffineAccess {
        node: NodeId(2),
        base: NodeId(9),
        stride: 2,
        offset: 1,
        is_write: true,
    };
    let same = dependence_distances(&[c, d], Some(8));
    assert_eq!(
        same.len(),
        2,
        "only the self-pairs: 2(i-j) == 1 has no integer solution"
    );
    assert!(same.iter().all(|dep| dep.from.node == dep.to.node));
}

// CEP:WHAT Reports a non-uniform distance when several in-range
//        solutions with different distances exist.
// CEP:WHY Catalogue 111 must mark 1*i == 2*j as non-uniform in range 4
//        (solutions (0,0) and (2,1)), not pick one distance.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES A None distance flags the non-uniform family.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:ID: JIT-a365
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
#[test]
fn cross_stride_multiple_solutions_report_non_uniform_distance() {
    let a = AffineAccess {
        node: NodeId(1),
        base: NodeId(9),
        stride: 1,
        offset: 0,
        is_write: true,
    };
    let b = AffineAccess {
        node: NodeId(2),
        base: NodeId(9),
        stride: 2,
        offset: 0,
        is_write: true,
    };
    let deps = dependence_distances(&[a, b], Some(4));
    assert_eq!(deps.len(), 3, "two self-pairs plus the cross pair");
    assert_eq!(deps[1].from.node, NodeId(1));
    assert_eq!(deps[1].to.node, NodeId(2));
    assert_eq!(
        deps[1].distance,
        None,
        "i == 2j solves to (0,0) and (2,1) in range: distances differ"
    );
}

// CEP:WHAT Scalar-replaces an aggregate whose single footprint bit is a
//        non-zero region class.
// CEP:WHY Catalogue 113 gates on the power-of-two footprint, not on
//        class zero; the gate must be class-generic.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Region class 1 with footprint 1<<1 covers the store-load
//        pair on the same chain.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:ID: JIT-a366
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
#[test]
fn scalar_replacement_covers_nonzero_region_class() {
    let mut b = Builder::new(2);
    let _start = b.start(vec![]);
    let alloc = b.effectful(Op::Allocate, Type::Ptr(Box::new(int())), vec![], &[1], 1 << 1);
    let zero = b.pure(Op::ConstInt(0), int(), vec![]);
    let five = b.pure(Op::ConstInt(5), int(), vec![]);
    let _s = b.effectful(
        Op::Store,
        Type::Tuple(vec![]),
        vec![alloc, zero, five],
        &[1],
        1 << 1,
    );
    let l0 = b.effectful(Op::Load, int(), vec![alloc, zero], &[1], 1 << 1);
    let _use = b.pure(Op::IAdd, int(), vec![l0, five]);
    let mut allocs = BTreeSet::new();
    allocs.insert(alloc);
    let stats = scalar_replacement(&mut b.graph, &allocs);
    assert_eq!(stats.fields_scalarized, 1);
    assert_eq!(stats.allocs_partial, 0);
    assert_eq!(stats.allocs_scalarized, 1);
    assert_eq!(stats.stores_bypassed, 1);
}

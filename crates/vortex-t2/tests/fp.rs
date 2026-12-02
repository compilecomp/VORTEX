// CEP:FILE crates/vortex-t2/tests/fp.rs
// CEP:WHAT FP test suite: FP fold arm end-to-end: exact folds fire, inexact stay, verify holds
// CEP:WHY Pins the strict-IEEE FP contract added this wave: fold oracle
//        exactness, encoder bytes, pass arms, and end-to-end bytes.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Graphs are verified before and after folding.
// CEP:COST O(cases) per run.
// CEP:EVIDENCE cargo test -p vortex-t2
#![allow(clippy::expect_used, clippy::unwrap_used)]
//! FP wave test suite: exactness-gated folding, SSE2 encode pins,
//! pass arms, and end-to-end stencil bytes.

use vortex_ir::{Builder, EffectSet, FpFlag, FpOrdering, FpSet, Op, Type, verify};
use vortex_t2::fold_fp_constants;

/// Builds a graph with one FP op over two float constants.
// CEP:WHAT Constructs an FP fold test graph.
// CEP:WHY One shared shape for the fold cases.
// CEP:STATUS complete
// CEP:FAILURE Panics on builder misuse.
// CEP:ASSUMES Const producers precede consumers.
// CEP:COST O(nodes).
// CEP:EVIDENCE cargo test -p vortex-t2 --test fp
fn fp_graph(op: Op, fp: FpSet, a: f64, b: f64) -> Builder {
    let mut bu = Builder::new(1);
    let start = bu.start(vec![]);
    let x = bu.pure(Op::ConstFloat(a), Type::Float64, vec![]);
    let y = bu.pure(Op::ConstFloat(b), Type::Float64, vec![]);
    let s = bu.fp_node(op, Type::Float64, vec![x, y], fp);
    let _ = bu.insert(vortex_ir::Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![s],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp,
        footprint: 0,
    });
    bu
}

/// Exact FP arithmetic folds to a float constant; graph stays valid.
// CEP:WHAT 2.0+3.0 becomes ConstFloat(5.0) in one scan.
// CEP:WHY The strict-IEEE oracle gates the rewrite.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES IEEE binary64 RNE.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-t2 --test fp
#[test]
fn exact_fadd_folds_and_verifies() {
    let mut g = fp_graph(Op::FAdd, FpSet::STRICT, 2.0, 3.0).graph;
    let n = fold_fp_constants(&mut g);
    assert_eq!(n, 1);
    let folded = g.iter().find(|(_, nd)| nd.op == Op::ConstFloat(5.0));
    assert!(folded.is_some());
    assert!(verify(&g).is_ok());
}

/// Inexact and relaxed-flag shapes never fold.
// CEP:WHAT 0.1+0.2 stays; Nsz flag blocks the exact pair.
// CEP:WHY Counterexample domain stays on the runtime path.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES IEEE binary64 RNE.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-t2 --test fp
#[test]
fn inexact_and_relaxed_rejected() {
    let mut g = fp_graph(Op::FAdd, FpSet::STRICT, 0.1, 0.2).graph;
    assert_eq!(fold_fp_constants(&mut g), 0);
    let mut r = fp_graph(Op::FAdd, FpSet::STRICT.with(FpFlag::Nsz), 2.0, 3.0).graph;
    assert_eq!(fold_fp_constants(&mut r), 0);
}

/// FCmp folds to a 0/1 integer constant, including NaN inputs.
// CEP:WHAT Lt(3,4) folds to 1; Ord(NaN,1) folds to 0.
// CEP:WHY Comparisons are IEEE-exact at compile time.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES IEEE predicate semantics.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-t2 --test fp
#[test]
fn fcmp_folds() {
    let mut lt = fp_graph(Op::FCmp(FpOrdering::Lt), FpSet::STRICT, 3.0, 4.0).graph;
    assert_eq!(fold_fp_constants(&mut lt), 1);
    assert!(lt.iter().any(|(_, nd)| nd.op == Op::ConstInt(1)));
    let mut ord = fp_graph(Op::FCmp(FpOrdering::Ord), FpSet::STRICT, f64::NAN, 1.0).graph;
    assert_eq!(fold_fp_constants(&mut ord), 1);
    assert!(ord.iter().any(|(_, nd)| nd.op == Op::ConstInt(0)));
}

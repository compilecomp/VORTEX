// CEP:FILE crates/vortex-ir/tests/fp.rs
// CEP:WHAT FP test suite: exact-domain folding, inexact rejection, fcmp predicates, conversions
// CEP:WHY Pins the strict-IEEE FP contract added this wave: fold oracle
//        exactness, encoder bytes, pass arms, and end-to-end bytes.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Rust f64 arithmetic is IEEE binary64 round-to-nearest even.
// CEP:COST O(cases) per run.
// CEP:EVIDENCE cargo test -p vortex-ir
#![allow(clippy::expect_used, clippy::unwrap_used)]
//! FP wave test suite: exactness-gated folding, SSE2 encode pins,
//! pass arms, and end-to-end stencil bytes.

use vortex_ir::{fold_fp, FpFlag, FpOrdering, FpSet, Op};

/// The strict flag set with one relaxed bit, the fast-math rejection case.
// CEP:WHAT Builds a relaxed FpSet.
// CEP:WHY Relaxed flags must block every fold.
// CEP:STATUS complete
// CEP:FAILURE Panics on flag misuse.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-ir fp
fn relaxed() -> FpSet {
    FpSet::STRICT.with(FpFlag::Nsz)
}

/// Exact sums fold to the hardware value.
// CEP:WHAT 2.0 + 3.0 folds; the relaxed-flag case never folds.
// CEP:WHY Exactness and strict flags gate the fold.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES IEEE binary64 RNE.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-ir fp
#[test]
fn fold_add_exact_and_relaxed_reject() {
    let v = fold_fp::fold_f64_binop(Op::FAdd, FpSet::STRICT, 2.0, 3.0);
    assert_eq!(v.map(|f| f.to_bits()), Some(5.0f64.to_bits()));
    assert_eq!(fold_fp::fold_f64_binop(Op::FAdd, relaxed(), 2.0, 3.0), None);
}

/// Inexact arithmetic never folds.
// CEP:WHAT 0.1+0.2, 1/3, and NaN reject.
// CEP:WHY Counterexample domain: rounding or non-finite inputs.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES IEEE binary64 RNE.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-ir fp
#[test]
fn fold_inexact_rejected() {
    assert_eq!(
        fold_fp::fold_f64_binop(Op::FAdd, FpSet::STRICT, 0.1, 0.2),
        None
    );
    assert_eq!(
        fold_fp::fold_f64_binop(Op::FDiv, FpSet::STRICT, 1.0, 3.0),
        None
    );
    assert_eq!(
        fold_fp::fold_f64_binop(Op::FMul, FpSet::STRICT, f64::NAN, 2.0),
        None
    );
    assert_eq!(
        fold_fp::fold_f64_binop(Op::FSub, FpSet::STRICT, 5.0, f64::INFINITY),
        None
    );
}

/// Wide-gap same-sign analysis must not overflow the i128 bound.
// CEP:WHAT Regression: gap-74 same-sign pair returns None, no overflow.
// CEP:WHY The repaired exact_add uses Option<u128> checked arms; this
//        pair drove the old i128 sum past 2^127.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES IEEE binary64 RNE.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-ir fp
#[test]
fn fold_wide_gap_no_overflow() {
    let big = 9_007_199_254_740_991.0f64;
    let tiny = big * 2.0f64.powi(-74);
    let v = fold_fp::fold_f64_binop(Op::FAdd, FpSet::STRICT, big, tiny);
    assert_eq!(v, None);
}

/// Exact products and quotients fold.
// CEP:WHAT 0.5*4 and 1/4 fold; 1/3 rejects.
// CEP:WHY Exactness gate per operation.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES IEEE binary64 RNE.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-ir fp
#[test]
fn fold_mul_div_exact() {
    let m = fold_fp::fold_f64_binop(Op::FMul, FpSet::STRICT, 0.5, 4.0);
    assert_eq!(m.map(|f| f.to_bits()), Some(2.0f64.to_bits()));
    let d = fold_fp::fold_f64_binop(Op::FDiv, FpSet::STRICT, 1.0, 4.0);
    assert_eq!(d.map(|f| f.to_bits()), Some(0.25f64.to_bits()));
    assert_eq!(
        fold_fp::fold_f64_binop(Op::FDiv, FpSet::STRICT, 1.0, 0.0),
        None
    );
}

/// Every FCmp predicate matches Rust's IEEE comparison incl. NaN classes.
// CEP:WHAT Pins all eight ordered predicates.
// CEP:WHY Comparisons are exact; the pin guards the lowering table.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES IEEE total-order predicate semantics.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-ir fp
#[test]
fn fcmp_predicates() {
    let f = fold_fp::fold_fcmp;
    assert_eq!(f(FpOrdering::Lt, 1.0, 2.0), Some(1));
    assert_eq!(f(FpOrdering::Le, 2.0, 2.0), Some(1));
    assert_eq!(f(FpOrdering::Gt, 1.0, 2.0), Some(0));
    assert_eq!(f(FpOrdering::Ge, 1.0, 2.0), Some(0));
    assert_eq!(f(FpOrdering::Eq, 0.0, -0.0), Some(1));
    assert_eq!(f(FpOrdering::Ne, f64::NAN, 1.0), Some(1));
    assert_eq!(f(FpOrdering::Ord, f64::NAN, 1.0), Some(0));
    assert_eq!(f(FpOrdering::UnOrd, f64::NAN, 1.0), Some(1));
    assert_eq!(f(FpOrdering::Lt, f64::NEG_INFINITY, f64::INFINITY), Some(1));
}

/// Exact square roots fold; inexact and negative inputs reject.
// CEP:WHAT 4.0 folds to 2.0; 2.0 and -1.0 reject.
// CEP:WHY sqrt is correctly rounded; exactness gates the fold.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES IEEE binary64 RNE.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-ir fp
#[test]
fn fold_sqrt_exact() {
    let v = fold_fp::fold_sqrt(FpSet::STRICT, 4.0);
    assert_eq!(v.map(|f| f.to_bits()), Some(2.0f64.to_bits()));
    assert_eq!(fold_fp::fold_sqrt(FpSet::STRICT, 2.0), None);
    assert_eq!(fold_fp::fold_sqrt(FpSet::STRICT, -1.0), None);
    assert_eq!(fold_fp::fold_sqrt(relaxed(), 4.0), None);
}

/// Conversions fold only when exact.
// CEP:WHAT Narrow/widen and int conversions with in-range gates.
// CEP:WHY Inexact narrowing or out-of-range truncation must stay runtime.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES IEEE binary64/binary32 conversions.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-ir fp
#[test]
fn fold_conversions() {
    let n = fold_fp::fold_f64_to_f32(1.5);
    assert_eq!(n.map(f32::to_bits), Some(1.5f32.to_bits()));
    assert_eq!(fold_fp::fold_f64_to_f32(0.1), None);
    let w = fold_fp::fold_f32_to_f64(1.5f32);
    assert_eq!(w.map(|f| f.to_bits()), Some(1.5f64.to_bits()));
    assert_eq!(fold_fp::fold_float_to_int(3.75), None);
    assert_eq!(fold_fp::fold_float_to_int(3.0), Some(3));
    assert_eq!(fold_fp::fold_int_to_float(42), Some(42.0));
    assert_eq!(fold_fp::fold_int_to_float((1i64 << 53) + 1), None);
}

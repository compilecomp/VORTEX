// CEP:FILE crates/vortex-ir/src/fold_fp.rs
// CEP:WHAT The FP constant-folding legality oracle: exactness and
//        IEEE-determinism gates for every floating-point opcode, plus the
//        folded-value computations.
// CEP:WHY Strict-IEEE folding may only replace a runtime op when the
//        compile-time result is bit-identical to the hardware result; the
//        gates here are the single source of truth shared by vortex-opt,
//        vortex-t2, and the z3 model in scripts/z3_opt_fp.py.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every gate returns None when exactness cannot be proven;
//        None means leave the op to the runtime, never guess.
// CEP:ASSUMES f64 arithmetic follows IEEE 754 binary64 round-to-nearest
//        even; inputs are finite unless a gate says otherwise.
// CEP:COST O(1) per query with fixed-width integer arithmetic (i128).
// CEP:EVIDENCE cargo test -p vortex-ir fp; scripts/z3_opt_fp.py
//! FP constant folding gates (exactness + determinism).
//!
//! Exact bit equality IS the legality gate (folding must produce the
//! bit-identical hardware result), so clippy::float_cmp is silenced at
//! module scope by contract, not by oversight.
#![allow(clippy::float_cmp)]

use crate::graph::{FpOrdering, Op};
use crate::types::{FpFlag, FpSet};

/// The exact bound 2^53, the largest integer scale binary64 represents
/// exactly with unit spacing.
const TWO_POW_53_F: f64 = 9_007_199_254_740_992.0;

/// The exact bound 2^53 as an integer.
const TWO_POW_53_I: i64 = 9_007_199_254_740_992;

/// The FP relaxation flags under which folding is legal: only the strict
/// set is IEEE-deterministic; relaxed sets license transforms the folded
/// value would violate.
// CEP:WHAT Reports whether a flag set permits folding.
// CEP:WHY Relaxed flags change legal results; folding must stay strict.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-ir fp
pub const fn foldable_flags(fp: FpSet) -> bool {
    !(fp.contains(FpFlag::Nsz)
        || fp.contains(FpFlag::Ninf)
        || fp.contains(FpFlag::Nnan)
        || fp.contains(FpFlag::Arcp)
        || fp.contains(FpFlag::Contract)
        || fp.contains(FpFlag::Reassoc)
        || fp.contains(FpFlag::Afn))
}

/// Sign, 53-bit integer mantissa (implicit bit restored), and scale of a
/// finite f64: value = sign * mant * 2^exp.
struct Dec {
    neg: bool,
    mant: u64,
    exp: i32,
}

/// Decomposes a finite f64 into integer form.
// CEP:WHAT Splits a f64 into sign, mantissa, and binary exponent.
// CEP:WHY Exactness checks are integer arithmetic on this form.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; callers keep non-finite values out.
// CEP:ASSUMES x.is_finite().
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-ir fp
// CEP:ID: JIT-a338
fn decompose(x: f64) -> Dec {
    let bits = x.to_bits();
    let neg = bits >> 63 == 1;
    let raw_exp = ((bits >> 52) & 0x7ff) as i32;
    let raw_mant = bits & 0xf_ffff_ffff_ffff;
    let (mant, exp) = if raw_exp == 0 {
        (raw_mant, -1074)
    } else {
        (raw_mant | 0x10_0000_0000_0000, raw_exp - 1075)
    };
    Dec { neg, mant, exp }
}

/// Number of significant bits of a magnitude.
// CEP:WHAT Counts significant bits.
// CEP:WHY Exactness means the result fits the 53-bit mantissa.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-ir fp
fn sig_bits(v: u128) -> u32 {
    128 - v.leading_zeros()
}

/// Whether an exact integer magnitude represents exactly in binary64:
/// trailing zero factors of two are normalization, not rounding, so only
/// the odd part must fit the 53-bit mantissa; zero is always exact.
// CEP:WHAT Gates representability of an exact integer magnitude.
// CEP:WHY 2+3 sums to a 54-bit pattern whose odd part is 3 bits; the
//        hardware result normalizes for free, so the fold must fire.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The magnitude is the exact mathematical result scaled by a
//        power of two; exponent-range cases are settled by the finite
//        check on the rounded value in the callers.
// CEP:COST O(bits) shift-strip on a u128, bounded by 128 steps.
// CEP:EVIDENCE cargo test -p vortex-ir fp; scripts/z3_opt_fp.py
fn fits_mantissa(v: u128) -> bool {
    v == 0 || sig_bits(v >> v.trailing_zeros()) <= 53
}

/// Whether the exact sum or difference of two finite f64 values fits the
/// 53-bit mantissa. Conservative on wide exponent gaps: those return
/// false, which only forgoes a fold and never folds inexact results.
// CEP:WHAT Gates exact add and subtract.
// CEP:WHY Folding may fire only when no rounding occurs.
// CEP:STATUS complete
// CEP:FAILURE False whenever rounding would occur or the gap exceeds the
//        74-bit i128 analysis bound.
// CEP:ASSUMES Both inputs finite.
// CEP:COST O(1) i128 arithmetic.
// CEP:EVIDENCE cargo test -p vortex-ir fp; scripts/z3_opt_fp.py
// CEP:ID: JIT-a339
fn exact_add(a: f64, b: f64) -> bool {
    let (da, db) = (decompose(a), decompose(b));
    let (big, small) = if da.exp >= db.exp { (da, db) } else { (db, da) };
    let gap = big.exp - small.exp;
    if gap > 74 {
        return false;
    }
    let shift = gap as u32;
    let mag = u128::from(big.mant);
    let shifted = u128::from(small.mant) << shift;
    // Every arm computes the magnitude of the exact result as Option<u128>:
    // same-sign arms use checked addition (the sum approaches 2^128 at the
    // 74-bit gap bound, beyond i128), mixed-sign arms take the u128
    // difference in whichever direction is representable, which is the
    // unsigned magnitude of the exact result. A None arm means the
    // analysis bound was hit: no fold, never an inexact result.
    let sum = match (big.neg, small.neg) {
        (false, false) | (true, true) => mag.checked_add(shifted),
        (false, true) => mag
            .checked_sub(shifted)
            .or_else(|| shifted.checked_sub(mag)),
        (true, false) => shifted
            .checked_sub(mag)
            .or_else(|| mag.checked_sub(shifted)),
    };
    match sum {
        Some(v) => fits_mantissa(v),
        None => false,
    }
}

/// Whether the exact product of two finite f64 values fits the mantissa.
// CEP:WHAT Gates exact multiplication.
// CEP:WHY Folding may fire only when no rounding occurs.
// CEP:STATUS complete
// CEP:FAILURE False whenever rounding would occur.
// CEP:ASSUMES Both inputs finite.
// CEP:COST O(1) i128 arithmetic.
// CEP:EVIDENCE cargo test -p vortex-ir fp; scripts/z3_opt_fp.py
// CEP:ID: JIT-a340
fn exact_mul(a: f64, b: f64) -> bool {
    let (da, db) = (decompose(a), decompose(b));
    let prod = u128::from(da.mant) * u128::from(db.mant);
    fits_mantissa(prod)
}

/// Whether the exact quotient of two finite f64 values is representable.
// CEP:WHAT Gates exact division.
// CEP:WHY Folding may fire only when no rounding occurs.
// CEP:STATUS complete
// CEP:FAILURE False for zero divisors and inexact quotients.
// CEP:ASSUMES Both inputs finite.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-ir fp; scripts/z3_opt_fp.py
// CEP:ID: JIT-a341
fn exact_div(a: f64, b: f64) -> bool {
    if b == 0.0 {
        return false;
    }
    let (da, db) = (decompose(a), decompose(b));
    if da.mant % db.mant != 0 {
        return false;
    }
    sig_bits(u128::from(da.mant / db.mant)) <= 53
}

/// Whether the IEEE square root of a finite non-negative f64 is exact.
// CEP:WHAT Gates exact square roots.
// CEP:WHY Folding may fire only when no rounding occurs.
// CEP:STATUS complete
// CEP:FAILURE False for inexact roots; negative input is false.
// CEP:ASSUMES None.
// CEP:COST O(1) integer root on a 128-bit magnitude.
// CEP:EVIDENCE cargo test -p vortex-ir fp; scripts/z3_opt_fp.py
// CEP:ID: JIT-a342
fn exact_sqrt(a: f64) -> bool {
    // Equivalent to !(a >= 0.0) but readable: NaN and negative inputs have
    // no exact IEEE root, so both reject.
    if a.is_nan() || a < 0.0 {
        return false;
    }
    let mut d = decompose(a);
    if d.exp % 2 != 0 {
        d.mant = match d.mant.checked_mul(2) {
            Some(m) => m,
            None => return false,
        };
        d.exp -= 1;
    }
    let m = u128::from(d.mant);
    if m == 0 {
        return true;
    }
    // 1 << 32 over-estimates the integer root of every m < 2^54, so the
    // Newton iteration only ever moves downward and cannot oscillate.
    let mut root: u128 = 1 << 32;
    while root * root > m {
        root = (root + m / root) / 2;
    }
    root * root == m && sig_bits(root) <= 53
}

/// Folds a binary FP op over finite constants when the flags are strict
/// and the IEEE result is exact; None leaves the op to the runtime.
// CEP:WHAT Computes the folded value of FAdd, FSub, FMul, or FDiv.
// CEP:WHY Shared legality oracle for vortex-opt and vortex-t2.
// CEP:STATUS complete
// CEP:FAILURE None when flags are relaxed, an input is non-finite, the
//        result is non-finite, or rounding would occur.
// CEP:ASSUMES Rust f64 ops are IEEE binary64 round-to-nearest even.
// CEP:COST O(1) per query.
// CEP:EVIDENCE cargo test -p vortex-ir fp; scripts/z3_opt_fp.py
// CEP:ID: JIT-a343
pub fn fold_f64_binop(op: Op, fp: FpSet, a: f64, b: f64) -> Option<f64> {
    if !foldable_flags(fp) || !a.is_finite() || !b.is_finite() {
        return None;
    }
    let exact = match op {
        Op::FAdd => exact_add(a, b),
        Op::FSub => exact_add(a, -b),
        Op::FMul => exact_mul(a, b),
        Op::FDiv => exact_div(a, b),
        _ => return None,
    };
    if !exact {
        return None;
    }
    let r = match op {
        Op::FAdd => a + b,
        Op::FSub => a - b,
        Op::FMul => a * b,
        _ => a / b,
    };
    if r.is_finite() {
        Some(r)
    } else {
        None
    }
}

/// Folds a strict FP comparison; comparisons are always IEEE-exact and
/// deterministic, so no exactness gate applies. Returns 0 or 1.
// CEP:WHAT Computes the folded truth of FCmp.
// CEP:WHY Total-order predicates are hardware-exact at compile time.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-ir fp; scripts/z3_opt_fp.py
// CEP:ID: JIT-a344
pub fn fold_fcmp(order: FpOrdering, a: f64, b: f64) -> Option<i64> {
    let truth = match order {
        FpOrdering::Eq => a == b,
        FpOrdering::Ne => a != b,
        FpOrdering::Lt => a < b,
        FpOrdering::Le => a <= b,
        FpOrdering::Gt => a > b,
        FpOrdering::Ge => a >= b,
        FpOrdering::Ord => !(a.is_nan() || b.is_nan()),
        FpOrdering::UnOrd => a.is_nan() || b.is_nan(),
    };
    Some(i64::from(truth))
}

/// Folds FSqrt when the root is exact and the input finite.
// CEP:WHAT Computes the folded square root.
// CEP:WHY sqrt is correctly rounded, so an exact root folds bit-safely.
// CEP:STATUS complete
// CEP:FAILURE None for negative, non-finite, or inexact-root inputs.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-ir fp
pub fn fold_sqrt(fp: FpSet, a: f64) -> Option<f64> {
    if !foldable_flags(fp) || !exact_sqrt(a) {
        return None;
    }
    let r = a.sqrt();
    if r.is_finite() {
        Some(r)
    } else {
        None
    }
}

/// Folds F64ToF32 when the narrowed value round-trips exactly.
// CEP:WHAT Gates and computes exact narrowing.
// CEP:WHY Inexact narrowing would change the program's value.
// CEP:STATUS complete
// CEP:FAILURE None when rounding to binary32 loses information.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-ir fp
// CEP:ID: JIT-a345
pub fn fold_f64_to_f32(a: f64) -> Option<f32> {
    if !a.is_finite() {
        return None;
    }
    let narrowed = a as f32;
    if f64::from(narrowed) == a {
        Some(narrowed)
    } else {
        None
    }
}

/// Folds F32ToF64 for finite inputs; widening is exact for every finite
/// value, and non-finite inputs keep their runtime semantics.
// CEP:WHAT Computes exact widening.
// CEP:WHY f32 to f64 never rounds for finite values.
// CEP:STATUS complete
// CEP:FAILURE None for non-finite inputs.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-ir fp
pub fn fold_f32_to_f64(a: f32) -> Option<f64> {
    if a.is_finite() {
        Some(f64::from(a))
    } else {
        None
    }
}

/// Folds FloatToInt when the value is an in-range integer; non-integral,
/// out-of-range, and non-finite values keep the runtime trap semantics.
// CEP:WHAT Gates and computes exact float-to-int truncation.
// CEP:WHY Truncation of a fractional value is not exactly representable.
// CEP:STATUS complete
// CEP:FAILURE None unless the value is an in-range integral f64.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-ir fp
// CEP:ID: JIT-a346
pub fn fold_float_to_int(a: f64) -> Option<i64> {
    if !a.is_finite() || a.trunc() != a {
        return None;
    }
    if (-TWO_POW_53_F..=TWO_POW_53_F).contains(&a) {
        Some(a as i64)
    } else {
        None
    }
}

/// Folds IntToFloat when the integer is exactly representable in binary64.
// CEP:WHAT Gates and computes exact int-to-float widening.
// CEP:WHY Integers beyond 2^53 round.
// CEP:STATUS complete
// CEP:FAILURE None for magnitudes above 2^53.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-ir fp
// CEP:ID: JIT-a347
pub fn fold_int_to_float(v: i64) -> Option<f64> {
    match v.checked_abs() {
        Some(a) if a <= TWO_POW_53_I => Some(v as f64),
        _ => None,
    }
}

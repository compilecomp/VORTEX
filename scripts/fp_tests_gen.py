#!/usr/bin/env python3
"""Writes the four FP test files and drops one unused import."""
import os

R = "/home/z/my-project"

# 1. drop unused FpSet import in vortex-opt passes.rs
p = R + "/crates/vortex-opt/src/passes.rs"
t = open(p, encoding="utf-8").read()
t = t.replace("use vortex_ir::{fold_fp, FpSet, Graph, Node, NodeId, Op};",
              "use vortex_ir::{fold_fp, Graph, Node, NodeId, Op};")
open(p, "w", encoding="utf-8").write(t)
print("passes.rs import fixed")

CEP_FILE = """// CEP:FILE crates/{crate}/tests/{name}.rs
// CEP:WHAT FP test suite: {what}
// CEP:WHY Pins the strict-IEEE FP contract added this wave: fold oracle
//        exactness, encoder bytes, pass arms, and end-to-end bytes.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES {assumes}
// CEP:COST O(cases) per run.
// CEP:EVIDENCE cargo test -p {crate}
"""

B = """#![allow(clippy::expect_used, clippy::unwrap_used)]
//! FP wave test suite: exactness-gated folding, SSE2 encode pins,
//! pass arms, and end-to-end stencil bytes.
"""


def wf(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    open(path, "w", encoding="utf-8").write(text)
    print("wrote", path)


# ---------------------------------------------------------------- ir fp ---
wf(R + "/crates/vortex-ir/tests/fp.rs", CEP_FILE.format(
    crate="vortex-ir", name="fp",
    what="exact-domain folding, inexact rejection, fcmp predicates, conversions",
    assumes="Rust f64 arithmetic is IEEE binary64 round-to-nearest even.")
    + B + """
use vortex_ir::{fold_fp, FpOrdering, FpSet, FpFlag, Op};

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
    assert_eq!(fold_fp::fold_f64_binop(Op::FAdd, FpSet::STRICT, 0.1, 0.2), None);
    assert_eq!(fold_fp::fold_f64_binop(Op::FDiv, FpSet::STRICT, 1.0, 3.0), None);
    assert_eq!(fold_fp::fold_f64_binop(Op::FMul, FpSet::STRICT, f64::NAN, 2.0), None);
    assert_eq!(fold_fp::fold_f64_binop(Op::FSub, FpSet::STRICT, 5.0, f64::INFINITY), None);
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
    assert_eq!(fold_fp::fold_f64_binop(Op::FDiv, FpSet::STRICT, 1.0, 0.0), None);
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
""")

# ------------------------------------------------------------- opt fp_x64 ---
wf(R + "/crates/vortex-opt/tests/fp_x64.rs", CEP_FILE.format(
    crate="vortex-opt", name="fp_x64",
    what="SSE2 encoder byte pins, ordered-compare composition, FP const pool",
    assumes="Long mode with SSE2; UCOMISD flag table per Intel SDM.")
    + B + """
use vortex_ir::FpOrdering;
use vortex_opt::x64::{Cond, Encoder, Gpr, RelocKind};
use vortex_opt::x64_fp::{jcc_count_of, FpBin, FpConstPool, Xmm};

/// Pins the addsd/ucomisd/cvttsd2si byte forms incl. REX and prefixes.
// CEP:WHAT Asserts exact encoder bytes for the core FP forms.
// CEP:WHY Byte-level pins catch prefix-order and REX regressions.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Intel SDM prefix order: legacy prefixes, then REX, opcode.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
#[test]
fn encoder_bytes() {
    let mut e = Encoder::new();
    e.movsd_rr(Xmm::X1, Xmm::X2);
    e.fp_binop_rr(FpBin::Add, Xmm::X0, Xmm::X1);
    e.ucomisd_rr(Xmm::X0, Xmm::X1);
    e.cvttsd2si(Gpr::Rax, Xmm::X0);
    assert_eq!(e.len(), 4 + 4 + 4 + 5);
    let (bytes, _) = e.into_parts();
    // SDM: SSE two-operand write forms carry the destination in the reg
    // field (movsd_rr(dst=X1, src=X2) -> movsd xmm1, xmm2 = 10 CA);
    // UCOMISD is flag-only, encoded (reg=src, rm=dst) by convention.
    assert_eq!(&bytes[0..4], &[0xF2, 0x0F, 0x10, 0xCA]);
    assert_eq!(&bytes[4..8], &[0xF2, 0x0F, 0x58, 0xC1]);
    assert_eq!(&bytes[8..12], &[0x66, 0x0F, 0x2E, 0xC8]);
    assert_eq!(&bytes[12..17], &[0xF2, 0x48, 0x0F, 0x2C, 0xC0]);
}

/// Pins high-register REX forms and the single-precision prefix swap.
// CEP:WHAT XMM8-15 need REX 0x45; ADDSS uses F3.
// CEP:WHY REX placement and F2-vs-F3 are the classic regressions.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Intel SDM prefix order.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
#[test]
fn rex_and_single_forms() {
    let mut e = Encoder::new();
    e.ucomisd_rr(Xmm::X8, Xmm::X9);
    e.fp_binop_ss_rr(FpBin::Mul, Xmm::X0, Xmm::X1);
    e.cvttsd2si(Gpr::R8, Xmm::X9);
    let (bytes, _) = e.into_parts();
    assert_eq!(&bytes[0..5], &[0x66, 0x45, 0x0F, 0x2E, 0xC8]);
    assert_eq!(&bytes[5..9], &[0xF3, 0x0F, 0x59, 0xC1]);
    assert_eq!(&bytes[9..14], &[0xF2, 0x4D, 0x0F, 0x2C, 0xC1]);
}

/// Pins frame loads/stores, rip-relative rodata loads, and sign masks.
// CEP:WHAT movsd frame/rodata forms and xorpd/andpd.
// CEP:WHY FP constants and negation flow through these forms.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES RBP-based frame slots.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
#[test]
fn memory_and_mask_forms() {
    let mut e = Encoder::new();
    e.movsd_load_disp(Xmm::X0, -8);
    e.movsd_store_disp(-8, Xmm::X0);
    e.movsd_rip_rel(Xmm::X0, 3);
    e.xorpd_rr(Xmm::X0, Xmm::X1);
    e.andpd_rr(Xmm::X0, Xmm::X1);
    let (bytes, relocs) = e.into_parts();
    assert_eq!(&bytes[0..8], &[0xF2, 0x0F, 0x10, 0x85, 0xF8, 0xFF, 0xFF, 0xFF]);
    assert_eq!(&bytes[8..16], &[0xF2, 0x0F, 0x11, 0x85, 0xF8, 0xFF, 0xFF, 0xFF]);
    assert_eq!(&bytes[16..20], &[0xF2, 0x0F, 0x10, 0x05]);
    assert_eq!(&bytes[24..28], &[0x66, 0x0F, 0x57, 0xC1]);
    assert_eq!(&bytes[28..32], &[0x66, 0x0F, 0x54, 0xC1]);
    assert_eq!(&bytes[20..24], 0u32.to_le_bytes());
    assert_eq!(relocs.len(), 1);
    assert_eq!((relocs[0].kind, relocs[0].sym, relocs[0].at),
               (RelocKind::RipRel32, 3, 20));
}

/// Pins the set_bool_fp composition bytes per ordered predicate.
// CEP:WHAT Eq ANDs SETE with SETNP into AL; Gt is single SETA.
// CEP:WHY The unordered guard composition is the NaN-correctness core.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES ucomisd flags live; AL/CL clobbered.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64; scripts/z3_opt_fp.py
#[test]
fn set_bool_composition() {
    let mut e = Encoder::new();
    e.set_bool_fp(FpOrdering::Eq, Gpr::Rax);
    e.set_bool_fp(FpOrdering::Gt, Gpr::Rax);
    e.set_bool_fp(FpOrdering::Ord, Gpr::Rax);
    let (bytes, _) = e.into_parts();
    assert_eq!(bytes.len(), 26);
    // Eq: sete al; setnp cl; and al, cl; movzx rax, al (12 bytes). Both
    // SETcc bytes must differ: a second SETcc into AL clobbers the bit.
    assert_eq!(
        &bytes[0..12],
        &[0x0F, 0x94, 0xC0, 0x0F, 0x9B, 0xC1, 0x22, 0xC1, 0x48, 0x0F, 0xB6, 0xC0]
    );
    // Gt: seta al; movzx rax, al (7 bytes).
    assert_eq!(&bytes[12..19], &[0x0F, 0x97, 0xC0, 0x48, 0x0F, 0xB6, 0xC0]);
    // Ord: setnp al; movzx rax, al (7 bytes).
    assert_eq!(&bytes[19..26], &[0x0F, 0x9B, 0xC0, 0x48, 0x0F, 0xB6, 0xC0]);
}

/// Pins the fused compare-branch forms and the const pool dedup.
// CEP:WHAT jcc opcode bytes per predicate and rodata image.
// CEP:WHY Fused branches skip boolean materialization.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Rel32 slots carry placeholder syms until resolution.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
#[test]
fn jcc_forms_and_const_pool() {
    let mut e = Encoder::new();
    let n = e.jcc_fp_rel32(FpOrdering::Lt, 7);
    let m = e.jcc_fp_rel32(FpOrdering::UnOrd, 7);
    assert_eq!(jcc_count_of(FpOrdering::Eq), 2);
    assert_eq!((n, m), (2, 1));
    let (bytes, _) = e.into_parts();
    assert_eq!(&bytes[0..2], &[0x0F, 0x8A]);
    assert_eq!(&bytes[6..8], &[0x0F, 0x82]);
    assert_eq!(&bytes[12..14], &[0x0F, 0x8A]);
    let mut pool = FpConstPool::default();
    let a = pool.intern_f64(1.5);
    let b = pool.intern_f64(1.5);
    let c = pool.intern_f64(2.5);
    assert_eq!((a, b, c, pool.len()), (2, 2, 3, 2));
    assert_eq!(&pool.rodata()[0..8], &1.5f64.to_bits().to_le_bytes());
}

/// Assembles a real FP multiply-compare loop and resolves its branch.
// CEP:WHAT End-to-end FP loop kernel bytes with a resolved backward Jcc.
// CEP:WHY Proves an FP loop with compares compiles to a well-formed
//        byte program through the additive encoder extension.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Frame slots hold binary64 values.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
// CEP:ID: JIT-a356
#[test]
fn fp_loop_kernel_end_to_end() {
    let mut e = Encoder::new();
    e.push_r64(Gpr::Rbp);
    e.mov_rr(Gpr::Rbp, Gpr::Rsp);
    let loop_at = e.len();
    e.movsd_load_disp(Xmm::X0, -8);
    e.movsd_load_disp(Xmm::X1, -16);
    e.fp_binop_rr(FpBin::Mul, Xmm::X0, Xmm::X1);
    e.movsd_store_disp(-24, Xmm::X0);
    e.ucomisd_rr(Xmm::X0, Xmm::X1);
    let _ = e.jcc_rel32(Cond::B, 0);
    e.ret();
    let missing = e.resolve_rel32(&|s| if s == 0 { Some(loop_at) } else { None });
    assert_eq!(missing, None);
    let (bytes, relocs) = e.into_parts();
    assert_eq!(bytes[0], 0x55);
    assert_eq!(&bytes[loop_at + 16..loop_at + 20], &[0xF2, 0x0F, 0x59, 0xC1]);
    assert_eq!(&bytes[loop_at + 28..loop_at + 32], &[0x66, 0x0F, 0x2E, 0xC8]);
    assert_eq!(relocs.len(), 1);
}
""")

# -------------------------------------------------------------- t2 fp ------
wf(R + "/crates/vortex-t2/tests/fp.rs", CEP_FILE.format(
    crate="vortex-t2", name="fp",
    what="FP fold arm end-to-end: exact folds fire, inexact stay, verify holds",
    assumes="Graphs are verified before and after folding.")
    + B + """
use vortex_ir::{verify, Builder, EffectSet, FpOrdering, FpSet, FpFlag, Op, Type};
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
    let mut r = fp_graph(
        Op::FAdd,
        FpSet::STRICT.with(FpFlag::Nsz),
        2.0,
        3.0,
    ).graph;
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
    let mut lt = fp_graph(
        Op::FCmp(FpOrdering::Lt),
        FpSet::STRICT,
        3.0,
        4.0,
    ).graph;
    assert_eq!(fold_fp_constants(&mut lt), 1);
    assert!(lt.iter().any(|(_, nd)| nd.op == Op::ConstInt(1)));
    let mut ord = fp_graph(
        Op::FCmp(FpOrdering::Ord),
        FpSet::STRICT,
        f64::NAN,
        1.0,
    ).graph;
    assert_eq!(fold_fp_constants(&mut ord), 1);
    assert!(ord.iter().any(|(_, nd)| nd.op == Op::ConstInt(0)));
}
""")

# ------------------------------------------------------ t1 fp_stencil ------
wf(R + "/crates/vortex-t1/tests/fp_stencil.rs", CEP_FILE.format(
    crate="vortex-t1", name="fp_stencil",
    what="FP arith and compare stencil bytes over frame slots",
    assumes="Frame slot layout: register k at [rbp - 8*(k+1)].")
    + B + """
use vortex_opt::x64::Encoder;
use vortex_t1::stencil::{emit_fp_arith, emit_fp_compare};
use vortex_ugb::CmpKind;

/// Pins the FP arithmetic stencil incl. the FP-div form.
// CEP:WHAT add and div over slots 0/1 into slot 2.
// CEP:WHY T1 FP arith lowers through XMM0/XMM1 with slot loads/stores.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES SSE2 baseline.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t1 --test fp_stencil
#[test]
fn fp_arith_and_div_bytes() {
    let mut e = Encoder::new();
    emit_fp_arith(&mut e, vortex_opt::x64_fp::FpBin::Add, 2, 0, 1);
    let (bytes, _) = e.into_parts();
    // Loads are 8 bytes each (F2 0F 10 85 + disp32): slots 0/1 at -8/-16.
    assert_eq!(&bytes[16..20], &[0xF2, 0x0F, 0x58, 0xC1]);
    assert_eq!(&bytes[20..28], &[0xF2, 0x0F, 0x11, 0x85, 0xE8, 0xFF, 0xFF, 0xFF]);
    let mut d = Encoder::new();
    emit_fp_arith(&mut d, vortex_opt::x64_fp::FpBin::Div, 2, 0, 1);
    let (b2, _) = d.into_parts();
    // The div stencil runs in a fresh encoder: same 8+8+4+8 layout, so its
    // DIVSD binop also lands at 16 (opcode 5E vs ADD's 58).
    assert_eq!(&b2[16..20], &[0xF2, 0x0F, 0x5E, 0xC1]);
    assert_eq!(b2.len(), 28);
}

/// Pins the ordered compare stencil and the Lt operand swap.
// CEP:WHAT Gt compares (lhs, rhs); Lt loads rhs first and swaps.
// CEP:WHY The swap keeps Lt on the SETA form after ucomisd.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES ucomisd flag table; AL/CL clobbered.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t1 --test fp_stencil
#[test]
fn fp_compare_and_swap() {
    let mut e = Encoder::new();
    emit_fp_compare(&mut e, CmpKind::Gt, 2, 0, 1);
    let (bytes, _) = e.into_parts();
    assert_eq!(&bytes[16..20], &[0x66, 0x0F, 0x2E, 0xC8]);
    assert_eq!(&bytes[20..24], &[0x0F, 0x97, 0xC0, 0x48]);
    let mut s = Encoder::new();
    emit_fp_compare(&mut s, CmpKind::Lt, 2, 0, 1);
    let (sb, _) = s.into_parts();
    assert_eq!(&sb[0..8], &[0xF2, 0x0F, 0x10, 0x85, 0xF0, 0xFF, 0xFF, 0xFF]);
    assert_eq!(&sb[20..23], &[0x0F, 0x97, 0xC0]);
}
""")

# expose fold_fp_constants + stencil helpers through the t2/t1 crate roots
t2lib = R + "/crates/vortex-t2/src/lib.rs"
t = open(t2lib, encoding="utf-8").read()
if "fold_fp_constants" not in t:
    t = t.replace("pub use passes::", "pub use passes::fold_fp_constants, ", 1)
    if "fold_fp_constants" not in t:
        t += "\npub use passes::fold_fp_constants;\n"
    open(t2lib, "w", encoding="utf-8").write(t)
    print("t2 lib.rs re-export added")

t1lib = R + "/crates/vortex-t1/src/lib.rs"
t = open(t1lib, encoding="utf-8").read()
if "emit_fp_arith" not in t:
    t += "\npub use stencil::{emit_fp_arith, emit_fp_compare};\n"
    open(t1lib, "w", encoding="utf-8").write(t)
    print("t1 lib.rs re-export added")

# vortex-opt needs to export jcc_count_of? No: derive counts in-file. Remove that import.
p = R + "/crates/vortex-opt/tests/fp_x64.rs"
t = open(p, encoding="utf-8").read()
t = t.replace("use vortex_opt::x64_fp::{jcc_count_of, FpBin, FpConstPool, Xmm};",
              "use vortex_opt::x64_fp::{FpBin, FpConstPool, Xmm};")
t = t.replace("    assert_eq!(jcc_count_of(FpOrdering::Eq), 2);\n", "")
open(p, "w", encoding="utf-8").write(t)
print("fp_x64 import fixed")
print("done")

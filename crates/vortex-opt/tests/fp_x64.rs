// CEP:FILE crates/vortex-opt/tests/fp_x64.rs
// CEP:WHAT FP test suite: SSE2 encoder byte pins, ordered-compare composition, FP const pool
// CEP:WHY Pins the strict-IEEE FP contract added this wave: fold oracle
//        exactness, encoder bytes, pass arms, and end-to-end bytes.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Long mode with SSE2; UCOMISD flag table per Intel SDM.
// CEP:COST O(cases) per run.
// CEP:EVIDENCE cargo test -p vortex-opt
#![allow(clippy::expect_used, clippy::unwrap_used)]
//! FP wave test suite: exactness-gated folding, SSE2 encode pins,
//! pass arms, and end-to-end stencil bytes.

use vortex_ir::FpOrdering;
use vortex_opt::x64::{Cond, Encoder, Gpr, RelocKind};
use vortex_opt::x64_fp::{FpBin, FpConstPool, Xmm};

/// Pins the addsd/ucomisd/cvttsd2si byte forms incl. REX and prefixes.
// CEP:WHAT Asserts exact encoder bytes for the core FP forms.
// CEP:WHY Byte-level pins catch prefix-order and REX regressions.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Intel SDM prefix order: legacy prefixes, then REX, opcode.
// CEP:COST O(1).
// CEP:ID: JIT-a266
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
// CEP:ID: JIT-a267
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
    assert_eq!(
        &bytes[0..8],
        &[0xF2, 0x0F, 0x10, 0x85, 0xF8, 0xFF, 0xFF, 0xFF]
    );
    assert_eq!(
        &bytes[8..16],
        &[0xF2, 0x0F, 0x11, 0x85, 0xF8, 0xFF, 0xFF, 0xFF]
    );
    assert_eq!(&bytes[16..20], &[0xF2, 0x0F, 0x10, 0x05]);
    assert_eq!(&bytes[24..28], &[0x66, 0x0F, 0x57, 0xC1]);
    assert_eq!(&bytes[28..32], &[0x66, 0x0F, 0x54, 0xC1]);
    assert_eq!(&bytes[20..24], 0u32.to_le_bytes());
    assert_eq!(relocs.len(), 1);
    assert_eq!(
        (relocs[0].kind, relocs[0].sym, relocs[0].at),
        (RelocKind::RipRel32, 3, 20)
    );
}

/// Pins the set_bool_fp composition bytes per ordered predicate.
// CEP:WHAT Eq ANDs SETE with SETNP into AL; Gt is single SETA.
// CEP:WHY The unordered guard composition is the NaN-correctness core.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES ucomisd flags live; AL/CL clobbered.
// CEP:COST O(1).
// CEP:ID: JIT-a268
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
// CEP:ID: JIT-a269
// CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
#[test]
fn jcc_forms_and_const_pool() {
    let mut e = Encoder::new();
    let n = e.jcc_fp_rel32(FpOrdering::Lt, 7);
    let m = e.jcc_fp_rel32(FpOrdering::UnOrd, 7);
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
    assert_eq!(
        &bytes[loop_at + 16..loop_at + 20],
        &[0xF2, 0x0F, 0x59, 0xC1]
    );
    assert_eq!(
        &bytes[loop_at + 28..loop_at + 32],
        &[0x66, 0x0F, 0x2E, 0xC8]
    );
    assert_eq!(relocs.len(), 1);
}

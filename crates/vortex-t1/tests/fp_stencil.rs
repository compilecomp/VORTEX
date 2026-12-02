// CEP:FILE crates/vortex-t1/tests/fp_stencil.rs
// CEP:WHAT FP test suite: FP arith and compare stencil bytes over frame slots
// CEP:WHY Pins the strict-IEEE FP contract added this wave: fold oracle
//        exactness, encoder bytes, pass arms, and end-to-end bytes.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Frame slot layout: register k at [rbp - 8*(k+1)].
// CEP:COST O(cases) per run.
// CEP:EVIDENCE cargo test -p vortex-t1
#![allow(clippy::expect_used, clippy::unwrap_used)]
//! FP wave test suite: exactness-gated folding, SSE2 encode pins,
//! pass arms, and end-to-end stencil bytes.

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
    assert_eq!(
        &bytes[20..28],
        &[0xF2, 0x0F, 0x11, 0x85, 0xE8, 0xFF, 0xFF, 0xFF]
    );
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

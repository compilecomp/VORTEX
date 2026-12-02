// CEP:FILE crates/vortex-opt/src/x64_fp.rs
// CEP:WHAT SSE2 scalar floating-point emission: XMM register forms for
//        movsd/movss, addsd/subsd/mulsd/divsd, sqrtsd, ucomisd with the
//        fused ordered-compare lowering, cvttsd2si/cvtsi2sd/cvtss2sd/
//        cvtsd2ss, xorpd/andpd sign masks, and binary64 rodata constants.
// CEP:WHY The integer encoder has no FP forms; FP programs need honest
//        XMM-operand emission with a separate register file and explicit
//        compare-lowering semantics.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE set_bool_fp clobbers AL and CL in addition to the declared
//        destination; operand swap for Lt/Le/Gt/Ge is handled by the
//        helpers, not by the caller.
// CEP:ASSUMES Long mode with SSE2 (baseline x86-64); UCOMISD flag table:
//        unordered ZF=PF=CF=1, greater ZF=CF=0, less CF=1, equal ZF=1.
// CEP:COST O(1) per instruction.
// CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64; scripts/z3_opt_fp.py
//! SSE2 scalar floating-point encoder extension.
//!
//! Lives beside `x64.rs` as an additive `impl Encoder` block: zero edits
//! to the integer encoder, one verified home for every FP byte form.

use crate::x64::{Cond, Encoder, Gpr, RelocKind};
use vortex_ir::FpOrdering;

/// SSE vector registers (encoding order matches the ModRM fields).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Xmm {
    /// XMM0.
    X0 = 0,
    /// XMM1.
    X1 = 1,
    /// XMM2.
    X2 = 2,
    /// XMM3.
    X3 = 3,
    /// XMM4.
    X4 = 4,
    /// XMM5.
    X5 = 5,
    /// XMM6.
    X6 = 6,
    /// XMM7.
    X7 = 7,
    /// XMM8.
    X8 = 8,
    /// XMM9.
    X9 = 9,
    /// XMM10.
    X10 = 10,
    /// XMM11.
    X11 = 11,
    /// XMM12.
    X12 = 12,
    /// XMM13.
    X13 = 13,
    /// XMM14.
    X14 = 14,
    /// XMM15.
    X15 = 15,
}

impl Xmm {
    fn code(self) -> u8 {
        self as u8
    }

    /// The high-bit of the register number (REX.R for reg, REX.B for rm).
    // CEP:WHAT Reports the register-number high bit.
    // CEP:WHY XMM8-15 need REX extension bits like GPR8-15.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
    pub fn high(self) -> bool {
        self.code() >= 8
    }

    /// The XMM scratch register this emitter reserves for shuffles.
    // CEP:WHAT Names the FP scratch register.
    // CEP:WHY Two-operand SSE needs an explicit, documented scratch so
    //        register pressure is honest at every call site.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Callers keep XMM7 free inside FP sequences.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
    pub fn scratch() -> Xmm {
        Xmm::X7
    }
}

/// SSE2 scalar double / scalar single opcode bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sse2 {
    MovDLoad,
    MovDStore,
    Add,
    Sub,
    Mul,
    Div,
    Sqrt,
    Ucomis,
    CvtSi2,
    CvtTts2i,
    CvtS2,
    XorP,
    AndP,
}

impl Sse2 {
    /// (prefix0, prefix1, opcode) for the double form.
    fn bytes_dp(self) -> (Option<u8>, u8, u8) {
        match self {
            Sse2::MovDLoad => (Some(0xF2), 0x0F, 0x10),
            Sse2::MovDStore => (Some(0xF2), 0x0F, 0x11),
            Sse2::Add => (Some(0xF2), 0x0F, 0x58),
            Sse2::Sub => (Some(0xF2), 0x0F, 0x5C),
            Sse2::Mul => (Some(0xF2), 0x0F, 0x59),
            Sse2::Div => (Some(0xF2), 0x0F, 0x5E),
            Sse2::Sqrt => (Some(0xF2), 0x0F, 0x51),
            Sse2::Ucomis => (Some(0x66), 0x0F, 0x2E),
            Sse2::CvtSi2 => (Some(0xF2), 0x0F, 0x2A),
            Sse2::CvtTts2i => (Some(0xF2), 0x0F, 0x2C),
            Sse2::CvtS2 => (Some(0xF2), 0x0F, 0x5A),
            Sse2::XorP => (Some(0x66), 0x0F, 0x57),
            Sse2::AndP => (Some(0x66), 0x0F, 0x54),
        }
    }

    /// The single-prefix variant of a double form (F2 becomes F3 for
    /// packed/scalar singles; UCOMISS and XORPS drop the prefix).
    fn single(self) -> (Option<u8>, u8, u8) {
        match self.bytes_dp() {
            (Some(0xF2), a, b) => (Some(0xF3), a, b),
            (Some(0x66), a, b) if b == 0x2E => (None, a, b),
            (Some(0x66), a, b) => (None, a, b),
            x => x,
        }
    }

    /// Emits the prefix, REX, opcode, ModRM, and immediate bytes.
    // CEP:WHAT Writes the encoded FP instruction bytes to the encoder.
    // CEP:WHY Prefix order (legacy before REX) is an Intel SDM 2.1
    //        requirement; wrong order changes instruction meaning.
    // CEP:STATUS complete
    // CEP:FAILURE Panics via the encoder on overflow; shapes are fixed.
    // CEP:ASSUMES The prefix selection pass already normalized 66/2E.
    // CEP:COST O(1) per instruction.
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
    fn emit(self, e: &mut Encoder, single: bool, rex_r: bool, rex_b: bool) {
        let (p0, p1, op) = if single {
            self.single()
        } else {
            self.bytes_dp()
        };
        // Legacy prefixes (66/F2/F3) precede REX; REX must be the last
        // prefix before the opcode (Intel SDM 2.1).
        if let Some(p) = p0 {
            e.push_byte(p);
        }
        let needs_rex = rex_r || rex_b;
        if needs_rex {
            let mut byte = 0x40u8;
            if rex_r {
                byte |= 0x4;
            }
            if rex_b {
                byte |= 0x1;
            }
            e.push_rex(byte);
        }
        e.push_byte(p1);
        e.push_byte(op);
    }
}

impl Encoder {
    /// MOVSD xmm1, xmm2/m64 (dst <- src) in the register form.
    // CEP:WHAT Encodes F2 0F 10 /r reg-reg.
    // CEP:WHY FP moves are the SSE counterpart of MOV r64, r64.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
    pub fn movsd_rr(&mut self, dst: Xmm, src: Xmm) {
        // MOVSD xmm1 <- xmm2: the destination sits in the reg field.
        Sse2::MovDLoad.emit(self, false, dst.high(), src.high());
        self.modrm_pub(3, dst.code(), src.code());
    }

    /// MOVSD xmm1, m64 from a frame slot: F2 0F 10 /r, mod=10, base RBP.
    // CEP:WHAT Encodes a frame-slot scalar-double load.
    // CEP:WHY FP frame slots mirror the integer value-word slots.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES disp fits 32 bits.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
    pub fn movsd_load_disp(&mut self, dst: Xmm, disp: i32) {
        Sse2::MovDLoad.emit(self, false, dst.high(), false);
        self.modrm_pub(2, dst.code(), Gpr::Rbp.code());
        self.imm32_pub(disp);
    }

    /// MOVSD m64, xmm1 to a frame slot: F2 0F 11 /r, mod=10, base RBP.
    // CEP:WHAT Encodes a frame-slot scalar-double store.
    // CEP:WHY FP results land back in frame slots.
    // CEP:STATUS complete
    // CEP:ASSUMES disp fits 32 bits.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
    pub fn movsd_store_disp(&mut self, disp: i32, src: Xmm) {
        Sse2::MovDStore.emit(self, false, src.high(), false);
        self.modrm_pub(2, src.code(), Gpr::Rbp.code());
        self.imm32_pub(disp);
    }

    /// MOVSD xmm1, [rip + disp32]: binary64 rodata constant load.
    // CEP:WHAT Encodes the rip-relative FP constant load.
    // CEP:WHY FP constants materialize through rodata, not movabs.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The loader resolves the RipRel32 symbol.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
    pub fn movsd_rip_rel(&mut self, dst: Xmm, disp_sym: usize) {
        Sse2::MovDLoad.emit(self, false, dst.high(), false);
        self.modrm_pub(0, dst.code(), 5);
        self.rel32_slot_pub(RelocKind::RipRel32, disp_sym);
    }

    /// Scalar double binop xmm1 <- xmm1 op xmm2/m64 (ADDSD family) in the
    /// register form; the caller shuffles operands into dst first.
    // CEP:WHAT Encodes ADDSD/SUBSD/MULSD/DIVSD reg-reg.
    // CEP:WHY Two-operand SSE folds the destination into the first source.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
    pub fn fp_binop_rr(&mut self, op: FpBin, dst: Xmm, src: Xmm) {
        let s = match op {
            FpBin::Add => Sse2::Add,
            FpBin::Sub => Sse2::Sub,
            FpBin::Mul => Sse2::Mul,
            FpBin::Div => Sse2::Div,
        };
        s.emit(self, false, dst.high(), src.high());
        self.modrm_pub(3, dst.code(), src.code());
    }

    /// Scalar single binop (ADDSS family) in the register form.
    // CEP:WHAT Encodes ADDSS/SUBSS/MULSS/DIVSS reg-reg.
    // CEP:WHY Binary32 paths use the F3-prefixed forms.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
    pub fn fp_binop_ss_rr(&mut self, op: FpBin, dst: Xmm, src: Xmm) {
        let s = match op {
            FpBin::Add => Sse2::Add,
            FpBin::Sub => Sse2::Sub,
            FpBin::Mul => Sse2::Mul,
            FpBin::Div => Sse2::Div,
        };
        s.emit(self, true, dst.high(), src.high());
        self.modrm_pub(3, dst.code(), src.code());
    }

    /// SQRTSD xmm1, xmm2/m64: correctly rounded double square root.
    // CEP:WHAT Encodes SQRTSD reg-reg.
    // CEP:WHY FSqrt lowers to the SSE square root.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
    pub fn sqrtsd_rr(&mut self, dst: Xmm, src: Xmm) {
        Sse2::Sqrt.emit(self, false, dst.high(), src.high());
        self.modrm_pub(3, dst.code(), src.code());
    }

    /// UCOMISD xmm1, xmm2/m64: unordered scalar double compare setting
    /// ZF, PF, CF (unordered: ZF=PF=CF=1). The arguments name the compare
    /// operands, not a write destination: the encoded form is
    /// UCOMISD src, dst, so SETA after it means src > dst. Compare
    /// direction is a flag convention here; the Lt/Le call sites swap.
    // CEP:WHAT Encodes UCOMISD reg-reg.
    // CEP:WHY FP compares fuse into branches through this flag form.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
    pub fn ucomisd_rr(&mut self, dst: Xmm, src: Xmm) {
        Sse2::Ucomis.emit(self, false, src.high(), dst.high());
        self.modrm_pub(3, src.code(), dst.code());
    }

    /// CVTTSD2SI r64, xmm1/m64: truncate double to signed 64-bit.
    // CEP:WHAT Encodes CVTTSD2SI.
    // CEP:WHY FloatToInt lowers to the truncating conversion.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES REX.W is always set for the r64 form.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
    pub fn cvttsd2si(&mut self, dst: Gpr, src: Xmm) {
        // F2 precedes REX; REX must be the last prefix before the opcode.
        // CVTTSD2SI r64 <- xmm1/m64: the destination r64 sits in the reg
        // field (REX.R), the source xmm in rm (REX.B). REX.W is set by
        // hand because the shared emit helper only covers REX.R/B.
        let (p0, p1, op) = Sse2::CvtTts2i.bytes_dp();
        if let Some(p) = p0 {
            self.push_byte(p);
        }
        let mut rex = 0x48u8;
        if dst.high() {
            rex |= 0x4;
        }
        if src.high() {
            rex |= 0x1;
        }
        self.push_rex(rex);
        self.push_byte(p1);
        self.push_byte(op);
        self.modrm_pub(3, dst.code(), src.code());
    }

    /// CVTSI2SD xmm1, r/m64: convert signed 64-bit integer to double.
    // CEP:WHAT Encodes CVTSI2SD from a GPR.
    // CEP:WHY IntToFloat lowers to the SSE integer conversion.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES REX.W is always set for the r64 form.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
    pub fn cvtsi2sd(&mut self, dst: Xmm, src: Gpr) {
        // F2 precedes REX; REX must be the last prefix before the opcode.
        // CVTSI2SD xmm1 <- r/m64: the destination xmm sits in the reg
        // field (REX.R), the source r64 in rm (REX.B). REX.W is set by
        // hand because the shared emit helper only covers REX.R/B.
        let (p0, p1, op) = Sse2::CvtSi2.bytes_dp();
        if let Some(p) = p0 {
            self.push_byte(p);
        }
        let mut rex = 0x48u8;
        if dst.high() {
            rex |= 0x4;
        }
        if src.high() {
            rex |= 0x1;
        }
        self.push_rex(rex);
        self.push_byte(p1);
        self.push_byte(op);
        self.modrm_pub(3, dst.code(), src.code());
    }

    /// CVTSS2SD xmm1, xmm2: widen binary32 to binary64.
    // CEP:WHAT Encodes CVTSS2SD reg-reg.
    // CEP:WHY F32ToF64 lowers to the widening conversion.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
    pub fn cvtss2sd(&mut self, dst: Xmm, src: Xmm) {
        Sse2::CvtS2.emit(self, true, dst.high(), src.high());
        self.modrm_pub(3, dst.code(), src.code());
    }

    /// CVTSD2SS xmm1, xmm2: narrow binary64 to binary32.
    // CEP:WHAT Encodes CVTSD2SS reg-reg.
    // CEP:WHY F64ToF32 lowers to the narrowing conversion.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
    pub fn cvtsd2ss(&mut self, dst: Xmm, src: Xmm) {
        Sse2::CvtS2.emit(self, false, dst.high(), src.high());
        self.modrm_pub(3, dst.code(), src.code());
    }

    /// XORPD xmm1, xmm2/m64 register form (sign masks for FNeg).
    // CEP:WHAT Encodes XORPD reg-reg.
    // CEP:WHY Negation XORs the sign bit from a rodata mask constant.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
    pub fn xorpd_rr(&mut self, dst: Xmm, src: Xmm) {
        Sse2::XorP.emit(self, false, dst.high(), src.high());
        self.modrm_pub(3, dst.code(), src.code());
    }

    /// ANDPD xmm1, xmm2/m64 register form (absolute-value masks).
    // CEP:WHAT Encodes ANDPD reg-reg.
    // CEP:WHY FAbs ANDs off the sign bit from a rodata mask constant.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
    pub fn andpd_rr(&mut self, dst: Xmm, src: Xmm) {
        Sse2::AndP.emit(self, false, dst.high(), src.high());
        self.modrm_pub(3, dst.code(), src.code());
    }

    /// Materializes an ordered FP comparison result in `dst` after the
    /// caller emitted ucomisd. Clobbers AL and CL.
    // CEP:WHAT Emits the SETcc composition for one FpOrdering.
    // CEP:WHY Ordered predicates need unordered guards on x86 flags:
    //        Gt/Ge are single SETA/SETAE (CF=0 implies ordered), Lt/Le
    //        swap operands at the call site, Eq ANDs SETE with SETNP, Ne
    //        ORs SETNE with SETP.
    // CEP:STATUS complete
    // CEP:FAILURE BadCondition cannot occur; AL/CL are clobbered.
    // CEP:ASSUMES ucomisd flags are live.
    // CEP:COST 1-4 instructions depending on the predicate.
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64; scripts/z3_opt_fp.py
    // CEP:ID: JIT-a348
    pub fn set_bool_fp(&mut self, order: FpOrdering, dst: Gpr) {
        match order {
            FpOrdering::Gt | FpOrdering::Ge | FpOrdering::Ord | FpOrdering::UnOrd => {
                let cc = match order {
                    FpOrdering::Gt => Cond::A,
                    FpOrdering::Ge => Cond::Ae,
                    FpOrdering::Ord => Cond::Np,
                    _ => Cond::P,
                };
                let _ = self.set_bool(cc, dst);
            }
            FpOrdering::Eq => {
                // sete al; setnp cl; and al, cl; movzx dst, al. Both SETcc
                // results must live in different bytes: a second SETcc
                // into AL would clobber the equality bit before the AND.
                self.buf.extend_from_slice(&[0x0F, 0x94, 0xC0]);
                self.buf.extend_from_slice(&[0x0F, 0x9B, 0xC1]);
                self.buf.extend_from_slice(&[0x22, 0xC1]);
                self.zero_extend_al_to(dst);
            }
            FpOrdering::Ne => {
                // setne al; setp cl; or al, cl; movzx dst, al. Unordered
                // counts as not-equal, matching IEEE FCmp Ne semantics.
                self.buf.extend_from_slice(&[0x0F, 0x95, 0xC0]);
                self.buf.extend_from_slice(&[0x0F, 0x9A, 0xC1]);
                self.buf.extend_from_slice(&[0x0A, 0xC1]);
                self.zero_extend_al_to(dst);
            }
            // Lt/Le are Gt/Ge on swapped operands: the caller must have
            // emitted ucomisd(src, dst). Emitted as A/AE on those flags.
            // set_bool already zero-extends into dst.
            FpOrdering::Lt => {
                let _ = self.set_bool(Cond::A, dst);
            }
            FpOrdering::Le => {
                let _ = self.set_bool(Cond::Ae, dst);
            }
        }
    }

    // CEP:WHAT Emits MOVZX r64, AL for the composed predicate byte.
    // CEP:WHY Predicates materialize as full value words.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
    fn zero_extend_al_to(&mut self, dst: Gpr) {
        self.rex_pub(true, false, dst.high());
        self.buf.push(0x0F);
        self.buf.push(0xB6);
        self.modrm_pub(3, dst.code(), Gpr::Rax.code());
    }

    /// Emits the branch sequence for an ordered FP compare after the
    /// caller emitted ucomisd. Returns the number of JCC instructions.
    // CEP:WHAT Emits fused compare-and-branch sequences.
    // CEP:WHY Fused lowering avoids materializing a boolean.
    // CEP:STATUS complete
    // CEP:FAILURE BadCondition cannot occur.
    // CEP:ASSUMES ucomisd flags are live.
    // CEP:COST 1-2 branches depending on the predicate.
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64; scripts/z3_opt_fp.py
    // CEP:ID: JIT-a349
    pub fn jcc_fp_rel32(&mut self, order: FpOrdering, sym: usize) -> usize {
        match order {
            FpOrdering::Gt => {
                let _ = self.jcc_rel32(Cond::A, sym);
                1
            }
            FpOrdering::Ge => {
                let _ = self.jcc_rel32(Cond::Ae, sym);
                1
            }
            FpOrdering::Ord => {
                let _ = self.jcc_rel32(Cond::Np, sym);
                1
            }
            FpOrdering::UnOrd => {
                let _ = self.jcc_rel32(Cond::P, sym);
                1
            }
            // Strict predicates need an unordered guard branch first.
            FpOrdering::Lt => {
                let _ = self.jcc_rel32(Cond::P, usize::MAX);
                let _ = self.jcc_rel32(Cond::B, sym);
                2
            }
            FpOrdering::Le => {
                let _ = self.jcc_rel32(Cond::P, usize::MAX);
                let _ = self.jcc_rel32(Cond::Be, sym);
                2
            }
            FpOrdering::Eq => {
                let _ = self.jcc_rel32(Cond::P, usize::MAX);
                let _ = self.jcc_rel32(Cond::E, sym);
                2
            }
            FpOrdering::Ne => {
                let _ = self.jcc_rel32(Cond::P, sym);
                let _ = self.jcc_rel32(Cond::Ne, sym);
                2
            }
        }
    }
}

/// Scalar FP binary operations sharing one opcode space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FpBin {
    /// ADDSD / ADDSS.
    Add,
    /// SUBSD / SUBSS.
    Sub,
    /// MULSD / MULSS.
    Mul,
    /// DIVSD / DIVSS.
    Div,
}

/// The binary64 rodata constant pool: deduplicates 8-byte patterns and
/// hands out rip-relative symbol ids.
#[derive(Debug, Default)]
pub struct FpConstPool {
    /// Interned bit patterns in first-use order (deterministic).
    consts: Vec<u64>,
}

impl FpConstPool {
    /// The first symbol id the loader assigns to FP rodata; ids 0 and 1
    /// stay reserved for the safepoint word and slow path.
    // CEP:WHAT Names the FP rodata symbol base.
    // CEP:WHY The safepoint conventions own symbols 0 and 1.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
    pub const SYMBOL_BASE: usize = 2;

    /// Interns a binary64 bit pattern, returning its rodata symbol.
    // CEP:WHAT Deduplicates a constant and returns its symbol id.
    // CEP:WHY Equal bit patterns must share one rodata slot.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES First-use order keeps emission deterministic.
    // CEP:COST O(pool) linear scan; pools are tiny.
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
    // CEP:ID: JIT-a350
    pub fn intern(&mut self, bits: u64) -> usize {
        if let Some(idx) = self.consts.iter().position(|c| *c == bits) {
            return Self::SYMBOL_BASE + idx;
        }
        self.consts.push(bits);
        Self::SYMBOL_BASE + (self.consts.len() - 1)
    }

    /// Interns an f64 value by its bit pattern.
    // CEP:WHAT Convenience wrapper over intern.
    // CEP:WHY Callers hold f64 values, not raw bits.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(pool).
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
    pub fn intern_f64(&mut self, v: f64) -> usize {
        self.intern(v.to_bits())
    }

    /// The little-endian rodata image; symbol i sits at byte 8*(i-base).
    // CEP:WHAT Produces the rodata bytes.
    // CEP:WHY The loader maps this image and resolves the symbols.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(pool).
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
    pub fn rodata(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.consts.len() * 8);
        for c in &self.consts {
            out.extend_from_slice(&c.to_le_bytes());
        }
        out
    }

    /// Number of interned constants.
    // CEP:WHAT Reports the pool size.
    // CEP:WHY Tests pin dedup behavior.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
    pub fn len(&self) -> usize {
        self.consts.len()
    }

    /// Whether the pool is empty.
    // CEP:WHAT Reports emptiness.
    // CEP:WHY Companion predicate for len (clippy convention).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.consts.is_empty()
    }
}

#!/usr/bin/env python3
"""FP end-to-end batch edit: repairs + additive FP arms across four crates.

Exact-match textual replacements, every one asserted. Idempotent.
"""
import os
import re
import sys

ROOT = "/home/z/my-project"


def patch(path, old, new, count=1, required=True):
    with open(path, encoding="utf-8") as f:
        text = f.read()
    if new in text and old not in text:
        print("skip (already applied):", os.path.basename(path), "|", old[:38].replace("\n", " "))
        return
    n = text.count(old)
    if n < count:
        if required:
            print("FAIL: pattern not found (%d<%d) in %s: %r" % (n, count, path, old[:60]))
            sys.exit(1)
        print("optional pattern missing:", path)
        return
    text = text.replace(old, new, count)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)
    print("patched:", os.path.basename(path), "|", old[:38].replace("\n", " "))


def append(path, extra):
    with open(path, "a", encoding="utf-8") as f:
        f.write(extra)
    print("appended:", os.path.basename(path))


# 1. x64_fp.rs repairs -------------------------------------------------------
XFP = ROOT + "/crates/vortex-opt/src/x64_fp.rs"

patch(XFP, """        let needs_rex = rex_r || rex_b;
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
        if let Some(p) = p0 {
            e.push_byte(p);
        }
        e.push_byte(p1);
        e.push_byte(op);""",
"""        // Legacy prefixes (66/F2/F3) precede REX; REX must be the last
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
        e.push_byte(op);""")

patch(XFP, """        let mut rex = 0x48u8;
        if dst.high() {
            rex |= 0x4;
        }
        if src.high() {
            rex |= 0x1;
        }
        self.push_rex(rex);
        self.push_byte(0xF2);
        self.push_byte(0x0F);
        self.push_byte(0x2C);""",
"""        // F2 precedes REX; REX must be the last prefix before the opcode.
        self.push_byte(0xF2);
        let mut rex = 0x48u8;
        if dst.high() {
            rex |= 0x4;
        }
        if src.high() {
            rex |= 0x1;
        }
        self.push_rex(rex);
        self.push_byte(0x0F);
        self.push_byte(0x2C);""")

patch(XFP, """        let mut rex = 0x48u8;
        if src.high() {
            rex |= 0x4;
        }
        if dst.high() {
            rex |= 0x1;
        }
        self.push_rex(rex);
        self.push_byte(0xF2);
        self.push_byte(0x0F);
        self.push_byte(0x2A);""",
"""        // F2 precedes REX; REX must be the last prefix before the opcode.
        self.push_byte(0xF2);
        let mut rex = 0x48u8;
        if src.high() {
            rex |= 0x4;
        }
        if dst.high() {
            rex |= 0x1;
        }
        self.push_rex(rex);
        self.push_byte(0x0F);
        self.push_byte(0x2A);""")

patch(XFP, "self.buf.extend_from_slice(&[0x30, 0xC1]);",
      "self.buf.extend_from_slice(&[0x22, 0xC1]);")
patch(XFP, "self.buf.extend_from_slice(&[0x08, 0xC1]);",
      "self.buf.extend_from_slice(&[0x0A, 0xC1]);")

# 2. graph.rs: stamp JIT-a337 on fp_ordering --------------------------------
patch(ROOT + "/crates/vortex-ir/src/graph.rs",
      "    pub fn fp_ordering(self) -> Option<FpOrdering> {",
      "    // CEP:ID: JIT-a337\n    pub fn fp_ordering(self) -> Option<FpOrdering> {")

# 3. vortex-opt passes.rs ----------------------------------------------------
OPT_PASSES = ROOT + "/crates/vortex-opt/src/passes.rs"
patch(OPT_PASSES, "use vortex_ir::{Graph, Node, NodeId, Op};",
      "use vortex_ir::{fold_fp, FpSet, Graph, Node, NodeId, Op};")
patch(OPT_PASSES, "    let folded = fold_constants(graph);",
      "    let folded = fold_constants(graph) + fold_fp_constants(graph);")
append(OPT_PASSES, '''

/// The folded value kind of an FP constant fold.
#[derive(Debug, Clone, Copy, PartialEq)]
enum FpFold {
    /// An integer result (FCmp predicates).
    Int(i64),
    /// A binary64 result (FAdd/FSub/FMul/FDiv).
    Float(f64),
}

/// Strict-IEEE FP folding: FAdd/FSub/FMul/FDiv and FCmp over constant
/// float pairs through the exactness-gated vortex-ir oracle. Inexact,
/// non-finite, and relaxed-flag cases stay for the runtime (no fast-math).
// CEP:WHAT Folds FP binops and FCmp over constant floats when the
//        vortex-ir oracle proves the fold exact and IEEE-deterministic.
// CEP:WHY Strict-IEEE folding may only fire when the compile-time value
//        is bit-identical to the hardware result; the oracle is the
//        single legality source shared with vortex-t2 and z3_opt_fp.py.
// CEP:STATUS complete
// CEP:FAILURE None decisions leave the op untouched; never guesses.
// CEP:ASSUMES Strict flags and finite constants are the only fold domain;
//        Rust f64 ops are IEEE binary64 round-to-nearest even.
// CEP:COST O(|N|).
// CEP:EVIDENCE cargo test -p vortex-opt --test fp_x64; scripts/z3_opt_fp.py
// CEP:ID: JIT-a351
pub fn fold_fp_constants(graph: &mut Graph) -> usize {
    let mut folded = 0usize;
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        let decision = {
            let n = match graph.node(id) {
                Some(n) => n,
                None => continue,
            };
            if n.op.class() != vortex_ir::NodeClass::Pure || n.data.len() != 2 {
                continue;
            }
            let ca = graph.node(n.data[0]).and_then(const_float);
            let cb = graph.node(n.data[1]).and_then(const_float);
            let (a, b) = match (ca, cb) {
                (Some(a), Some(b)) => (a, b),
                _ => continue,
            };
            match n.op {
                Op::FAdd | Op::FSub | Op::FMul | Op::FDiv => {
                    fold_fp::fold_f64_binop(n.op, n.fp, a, b).map(FpFold::Float)
                }
                Op::FCmp(order) => fold_fp::fold_fcmp(order, a, b).map(FpFold::Int),
                _ => None,
            }
        };
        match decision {
            Some(FpFold::Float(v)) => {
                let n = graph.node_mut(id).expect("node exists");
                n.op = Op::ConstFloat(v);
                n.data.clear();
                folded += 1;
            }
            Some(FpFold::Int(v)) => {
                let n = graph.node_mut(id).expect("node exists");
                n.op = Op::ConstInt(v);
                n.data.clear();
                folded += 1;
            }
            None => {}
        }
    }
    folded
}

/// The binary64 value of a constant-float node.
// CEP:WHAT Reads a ConstFloat payload.
// CEP:WHY FP folding needs the operands' values.
// CEP:STATUS complete
// CEP:FAILURE None for non-constant nodes.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-opt
fn const_float(n: &Node) -> Option<f64> {
    match n.op {
        Op::ConstFloat(v) => Some(v),
        _ => None,
    }
}
''')

# 4. vortex-t2 passes.rs -----------------------------------------------------
T2_PASSES = ROOT + "/crates/vortex-t2/src/passes.rs"
append(T2_PASSES, '''

/// The value kind of a folded FP node.
#[derive(Debug, Clone, Copy, PartialEq)]
enum FpValue {
    /// A binary64 constant.
    Float(f64),
    /// A 0/1 comparison result.
    Int(i64),
}

/// One-scan FP constant folding: pure FP binops and FCmp over constant
/// float pairs fold through the exactness-gated vortex-ir oracle; every
/// other FP shape stays for the backend. Single scan, no fixed point.
// CEP:WHAT Folds exact FP binops and FCmp over constant floats.
// CEP:WHY 6.4 Class 0: one linear scan with O(1) work per node, strict
//        IEEE only (no fast-math), sharing the vortex-ir oracle with
//        vortex-opt and the z3 model.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; None decisions leave the node untouched.
// CEP:ASSUMES Const producers precede their consumers.
// CEP:COST O(|IR|).
// CEP:EVIDENCE cargo test -p vortex-t2 --test fp; scripts/z3_opt_fp.py
// CEP:ID: JIT-a352
pub fn fold_fp_constants(graph: &mut vortex_ir::Graph) -> usize {
    let mut folded = 0;
    for idx in 0..graph.len() {
        let id = NodeId(idx);
        let Some(node) = graph.node(id) else {
            continue;
        };
        let pair: Option<(f64, f64)> = match (&node.op, node.data.as_slice()) {
            (Op::FAdd | Op::FSub | Op::FMul | Op::FDiv | Op::FCmp(_), [a, b]) => {
                match (
                    graph.node(*a).map(|n| &n.op),
                    graph.node(*b).map(|n| &n.op),
                ) {
                    (Some(Op::ConstFloat(x)), Some(Op::ConstFloat(y))) => Some((*x, *y)),
                    _ => None,
                }
            }
            _ => None,
        };
        let Some((x, y)) = pair else {
            continue;
        };
        let decision = match node.op {
            Op::FAdd | Op::FSub | Op::FMul | Op::FDiv => {
                vortex_ir::fold_fp::fold_f64_binop(node.op, node.fp, x, y)
                    .map(FpValue::Float)
            }
            Op::FCmp(order) => {
                vortex_ir::fold_fp::fold_fcmp(order, x, y).map(FpValue::Int)
            }
            _ => None,
        };
        let Some(value) = decision else {
            continue;
        };
        let Some(node) = graph.node_mut(id) else {
            continue;
        };
        match value {
            FpValue::Float(v) => {
                node.op = Op::ConstFloat(v);
                node.data.clear();
                node.ctrl.clear();
            }
            FpValue::Int(v) => fold_into_const_int(node, v),
        }
        folded += 1;
    }
    folded
}
''')

# 5. mach.rs -----------------------------------------------------------------
MACH = ROOT + "/crates/vortex-opt/src/mach.rs"

patch(MACH, """    /// Return from the function.
    Ret,
}""",
"""    /// Return from the function.
    Ret,
    /// Scalar double add (ADDSD).
    FAddRR,
    /// Scalar double subtract (SUBSD).
    FSubRR,
    /// Scalar double multiply (MULSD).
    FMulRR,
    /// Scalar double divide (DIVSD).
    FDivRR,
    /// Scalar double minimum (MINSD lowering).
    FMinRR,
    /// Scalar double maximum (MAXSD lowering).
    FMaxRR,
    /// Scalar double negate through the sign mask (XORPD).
    FNegRR,
    /// Scalar double absolute value (ANDPD).
    FAbsRR,
    /// Scalar double square root (SQRTSD).
    FSqrtRR,
    /// Ordered FP compare into an integer boolean (UCOMISD + SETcc).
    FCmpRR,
    /// Materialize a binary64 constant from rodata bits.
    FConst,
    /// Copy an FP value between XMM registers.
    FMoveRR,
    /// Convert signed 64-bit integer to binary64 (CVTSI2SD).
    CvtSi2Fd,
    /// Truncate binary64 to signed 64-bit (CVTTSD2SI).
    CvtTd2Si,
    /// Narrow binary64 to binary32 (CVTSD2SS).
    CvtD2S,
    /// Widen binary32 to binary64 (CVTSS2SD).
    CvtS2D,
}""")

patch(MACH, """        match self {
            MOp::LoadRM => 4,
            MOp::MulRR => 3,
            MOp::Branch | MOp::Jump | MOp::Ret => 1,
            _ => 1,
        }""",
"""        match self {
            MOp::LoadRM => 4,
            MOp::MulRR => 3,
            // FP model latencies: SSE2 scalar double on the model target
            // (documented model latencies: addsd/subsd/mulsd 4, divsd
            // ~14, sqrtsd ~14, conversions/const loads 4).
            MOp::FAddRR
            | MOp::FSubRR
            | MOp::FMulRR
            | MOp::FMinRR
            | MOp::FMaxRR
            | MOp::CvtSi2Fd
            | MOp::CvtTd2Si
            | MOp::CvtD2S
            | MOp::CvtS2D
            | MOp::FConst => 4,
            MOp::FDivRR | MOp::FSqrtRR => 14,
            MOp::Branch | MOp::Jump | MOp::Ret => 1,
            _ => 1,
        }""")

patch(MACH, """        match self {
            MOp::LoadRM | MOp::StoreMR => Unit::Mem,
            MOp::MulRR => Unit::Mul,
            MOp::Branch | MOp::Jump | MOp::Ret => Unit::Branch,
            _ => Unit::Alu,
        }""",
"""        match self {
            MOp::LoadRM | MOp::StoreMR => Unit::Mem,
            MOp::MulRR => Unit::Mul,
            MOp::Branch | MOp::Jump | MOp::Ret => Unit::Branch,
            MOp::FAddRR
            | MOp::FSubRR
            | MOp::FMulRR
            | MOp::FDivRR
            | MOp::FMinRR
            | MOp::FMaxRR
            | MOp::FNegRR
            | MOp::FAbsRR
            | MOp::FSqrtRR
            | MOp::FCmpRR
            | MOp::FMoveRR
            | MOp::CvtSi2Fd
            | MOp::CvtTd2Si
            | MOp::CvtD2S
            | MOp::CvtS2D => Unit::Fp,
            MOp::FConst => Unit::Mem,
            _ => Unit::Alu,
        }""")

patch(MACH, """            MOp::MovRI | MOp::Jump | MOp::Ret | MOp::Branch => (0, 1),
            MOp::LoadRM => (1, 1),
            MOp::StoreMR => (2, 0),
            _ => (2, 1),""",
"""            MOp::MovRI | MOp::Jump | MOp::Ret | MOp::Branch | MOp::FConst => (0, 1),
            MOp::LoadRM | MOp::MovRR | MOp::FMoveRR => (1, 1),
            MOp::StoreMR => (2, 0),
            MOp::FNegRR
            | MOp::FAbsRR
            | MOp::FSqrtRR
            | MOp::CvtSi2Fd
            | MOp::CvtTd2Si
            | MOp::CvtD2S
            | MOp::CvtS2D => (1, 1),
            _ => (2, 1),""")

patch(MACH, """    /// Branch unit.
    Branch,
}""",
"""    /// Branch unit.
    Branch,
    /// Floating-point / SSE scalar unit.
    Fp,
}""")

patch(MACH, """            _ => return Err(MachError::Unsupported { node: *id }),
        }
    }
    Ok(())
}""",
"""            Op::ConstFloat(v) => {
                let d = func.new_vreg();
                func.emit(MInstr {
                    op: MOp::FConst,
                    operands: vec![d as u64, v.to_bits()],
                    label: None,
                });
            }
            Op::FAdd | Op::FSub | Op::FMul | Op::FDiv | Op::FMin | Op::FMax => {
                let d = func.new_vreg();
                func.emit(MInstr {
                    op: select_fp_bin(n.op),
                    operands: vec![d as u64, 0, 0],
                    label: None,
                });
            }
            Op::FNeg | Op::FAbs | Op::FSqrt => {
                let d = func.new_vreg();
                let mop = match n.op {
                    Op::FNeg => MOp::FNegRR,
                    Op::FAbs => MOp::FAbsRR,
                    _ => MOp::FSqrtRR,
                };
                func.emit(MInstr {
                    op: mop,
                    operands: vec![d as u64, 0],
                    label: None,
                });
            }
            Op::FCmp(_) => {
                let d = func.new_vreg();
                func.emit(MInstr {
                    op: MOp::FCmpRR,
                    operands: vec![d as u64, 0, 0],
                    label: None,
                });
            }
            Op::F64ToF32 | Op::F32ToF64 | Op::FloatToInt | Op::IntToFloat => {
                let d = func.new_vreg();
                let mop = match n.op {
                    Op::F64ToF32 => MOp::CvtD2S,
                    Op::F32ToF64 => MOp::CvtS2D,
                    Op::FloatToInt => MOp::CvtTd2Si,
                    _ => MOp::CvtSi2Fd,
                };
                func.emit(MInstr {
                    op: mop,
                    operands: vec![d as u64, 0],
                    label: None,
                });
            }
            _ => return Err(MachError::Unsupported { node: *id }),
        }
    }
    Ok(())
}

/// Maps one FP binary opcode to its machine form.
// CEP:WHAT Returns the FP RR machine opcode for an FP binary ET-SoN op.
// CEP:WHY Selection dispatch stays a table-like mapping.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail over the matched subset.
// CEP:ASSUMES Called only for the six FP binary opcodes.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-opt
// CEP:ID: JIT-a353
fn select_fp_bin(op: Op) -> MOp {
    match op {
        Op::FAdd => MOp::FAddRR,
        Op::FSub => MOp::FSubRR,
        Op::FMul => MOp::FMulRR,
        Op::FDiv => MOp::FDivRR,
        Op::FMin => MOp::FMinRR,
        _ => MOp::FMaxRR,
    }
}""")

# 6. sched.rs ----------------------------------------------------------------
SCHED = ROOT + "/crates/vortex-opt/src/sched.rs"
patch(SCHED, """    /// Per-cycle branch capacity.
    pub branch: usize,
}""",
"""    /// Per-cycle branch capacity.
    pub branch: usize,
    /// Per-cycle floating-point (FP/SSE scalar) capacity.
    pub fp: usize,
}""")
patch(SCHED, """            alu: 2,
            mul: 1,
            mem: 1,
            branch: 1,
        }""",
"""            alu: 2,
            mul: 1,
            mem: 1,
            branch: 1,
            fp: 1,
        }""")
patch(SCHED, """            Unit::Mem => self.mem,
            Unit::Branch => self.branch,
        }""",
"""            Unit::Mem => self.mem,
            Unit::Branch => self.branch,
            Unit::Fp => self.fp,
        }""")
patch(SCHED, "for unit in [Unit::Alu, Unit::Mul, Unit::Mem, Unit::Branch] {",
      "for unit in [Unit::Alu, Unit::Mul, Unit::Mem, Unit::Branch, Unit::Fp] {")

# Patch every remaining TargetModel struct literal that lacks the fp field.
lit = re.compile(r"(TargetModel \{[^{}]*branch: \d+,\n(\s*)\})", re.M)
for dirpath, _dirs, files in os.walk(ROOT + "/crates"):
    for name in sorted(files):
        if not name.endswith(".rs"):
            continue
        p = os.path.join(dirpath, name)
        with open(p, encoding="utf-8") as f:
            text = f.read()
        if "TargetModel {" not in text:
            continue
        def add_fp(m):
            blob = m.group(1)
            if "fp:" in blob:
                return blob
            ind = m.group(2)
            return blob[: blob.rindex("}")] + ind + "    fp: 1,\n" + ind + "}"
        new_text, n = lit.subn(add_fp, text)
        if n:
            with open(p, "w", encoding="utf-8") as f:
                f.write(new_text)
            print("TargetModel literal(s) patched in:", p, n)

# 7. t1 stencil.rs -----------------------------------------------------------
STENCIL = ROOT + "/crates/vortex-t1/src/stencil.rs"
T1_TOML = ROOT + "/crates/vortex-t1/Cargo.toml"
patch(T1_TOML, 'vortex-opt = { path = "../vortex-opt" }',
      'vortex-opt = { path = "../vortex-opt" }\nvortex-ir = { path = "../vortex-ir" }')
patch(STENCIL,
      "use vortex_opt::x64::{Alu, Cond, Encoder, Gpr, Reloc, RelocKind, SAFEPOINT_SLOW_SYM};",
      "use vortex_ir::FpOrdering;\nuse vortex_opt::x64::{\n    Alu, Cond, Encoder, Gpr, Reloc, RelocKind, SAFEPOINT_SLOW_SYM,\n};\nuse vortex_opt::x64_fp::{FpBin, Xmm};")

append(STENCIL, '''
/// Emits one scalar-double FP arithmetic stencil (add/sub/mul/div) over
/// frame slots: lhs -> XMM0, rhs -> XMM1, XMM0 <- XMM0 op XMM1, store.
// CEP:WHAT Copies the FP arithmetic stencil and patches its slots.
// CEP:WHY FP arithmetic in T1 lowers through SSE2 scalar double with
//        honest XMM register forms; DIV shares the binop stencil, which
//        is the FP-div coverage T1 needs.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; operand slots are frame displacements.
// CEP:ASSUMES The three slots hold binary64 values.
// CEP:COST O(1) per instruction.
// CEP:EVIDENCE cargo test -p vortex-t1 --test fp_stencil
// CEP:ID: JIT-a354
pub fn emit_fp_arith(e: &mut Encoder, op: FpBin, dst: u16, lhs: u16, rhs: u16) {
    e.movsd_load_disp(Xmm::X0, slot(lhs));
    e.movsd_load_disp(Xmm::X1, slot(rhs));
    e.fp_binop_rr(op, Xmm::X0, Xmm::X1);
    e.movsd_store_disp(slot(dst), Xmm::X0);
}

/// Emits one ordered FP compare stencil over frame slots through UGB's
/// CmpKind: Gt/Ge/Eq/Ne compare (lhs, rhs) directly; Lt/Le swap operands,
/// the x86 ordered-compare operand swap, so the A/AE SETcc forms apply.
/// NaN guards come from set_bool_fp's ordered-compare composition.
// CEP:WHAT Copies the FP compare stencil and patches its slots.
// CEP:WHY T1 FP compares lower through UCOMISD with the fused SETcc
//        composition; operand swap keeps Lt/Le on the A/AE forms.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the CmpKind match is total.
// CEP:ASSUMES The two slots hold binary64 values; flags are live after
//        ucomisd; AL and CL are clobbered by the composition.
// CEP:COST O(1) per instruction.
// CEP:EVIDENCE cargo test -p vortex-t1 --test fp_stencil; scripts/z3_opt_fp.py
// CEP:ID: JIT-a355
pub fn emit_fp_compare(e: &mut Encoder, kind: CmpKind, dst: u16, lhs: u16, rhs: u16) {
    let (first, second, order) = match kind {
        CmpKind::Lt => (rhs, lhs, FpOrdering::Lt),
        CmpKind::Le => (rhs, lhs, FpOrdering::Le),
        CmpKind::Gt => (lhs, rhs, FpOrdering::Gt),
        CmpKind::Ge => (lhs, rhs, FpOrdering::Ge),
        CmpKind::Eq => (lhs, rhs, FpOrdering::Eq),
        CmpKind::Ne => (lhs, rhs, FpOrdering::Ne),
    };
    e.movsd_load_disp(Xmm::X0, slot(first));
    e.movsd_load_disp(Xmm::X1, slot(second));
    e.ucomisd_rr(Xmm::X0, Xmm::X1);
    e.set_bool_fp(order, Gpr::Rax);
    store_rax(e, dst);
}
''')

print("batch edit complete")

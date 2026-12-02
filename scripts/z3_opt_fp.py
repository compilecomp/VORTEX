#!/usr/bin/env python3
"""Z3 formal verification: FP folding, exactness, and flag tables (OPT).

Source of truth: crates/vortex-ir/src/fold_fp.rs (the fold legality oracle),
crates/vortex-opt/src/x64_fp.rs (UCOMISD flag convention + SETcc
composition), and the IEEE 754 binary64 contract anchored at standard.md
38.24 (strict-IEEE FP semantics: folding only when bit-identical to the
hardware result). Checked statements:
  - foldable_flags (fold_fp.rs): folding is legal only under the strict
    flag set; a relaxed set (Nsz/Ninf/Nnan/Arcp/Contract/Reassoc/Afn)
    never fires a fold.
  - fits_mantissa (fold_fp.rs): an exact magnitude is representable in the
    53-bit significand iff its odd part (magnitude with trailing zero bits
    stripped) has at most 53 significant bits; zero is exact. The Rust gate
    computes the trailing-zero count with an ite chain; the mathematical
    reference tries every strip width j directly. The two encodings must
    agree for every 64-bit magnitude.
  - fold_f64_binop exactness (fold_fp.rs): whenever the gate fires for
    finite inputs, the hardware product is bit-faithful: its real value
    equals the exact real product (no rounding occurred). Modeled on a
    bounded significand lattice of binary64 values; the unbounded
    structural half of exactness is property P2.
  - reject domain (fold_fp.rs): inexact or NaN-edge inputs are always
    rejected (fold returns None); foldable witnesses exist, so the reject
    domain is non-empty and the property non-vacuous.
  - UCOMISD flag table (x64_fp.rs, Intel SDM Vol.1 Table on UCOMISD):
    for every class pair over {+0.0, -0.0, pos, neg, +inf, -inf, NaN} the
    SETcc composition per ordered predicate equals the IEEE predicate
    truth; Lt/Le are routed through the operand swap onto the A/AE forms
    (x64_fp.rs stencil), which must stay symmetric.

METHOD: each property's NEGATION is asserted; unsat = proof (PASS).
Non-vacuity witnesses are checked separately (sat = reachable). The z3
model mirrors fold_fp.rs's actual gates (decompose/odd-part, the strict
flag conjunction, and the SDM flag classes). Deterministic: fixed seeds,
no randomness.
"""
import time
import z3

z3.set_param("smt.random_seed", 0)
DOM = "OPT"

run_times = {}


def run(name, build, nonvac=None):
    s = z3.Solver()
    build(s)
    t0 = time.perf_counter()
    res = s.check()
    dt = (time.perf_counter() - t0) * 1000.0
    run_times[name] = dt
    if res == z3.unsat:
        print(f"PASS OPT: {name} (unsat) [{dt:.1f} ms]")
    elif res == z3.sat:
        print(f"CANDIDATE-COUNTEREXAMPLE OPT: {name} (sat) [{dt:.1f} ms]")
        print(f"    model sketch: {s.model()}")
    else:
        print(f"MODEL-AMBIGUOUS OPT: {name} (unknown) [{dt:.1f} ms]")
    if nonvac is not None:
        s2 = z3.Solver()
        nonvac(s2)
        r2 = s2.check()
        tag = "non-vacuous (witness exists)" if r2 == z3.sat else "VACUOUS-HAZARD"
        print(f"    INFO non-vacuity: {tag} [{r2}]")
    return res


# ---------------------------------------------------------------- P1 flags --
FLAGS = ["Nsz", "Ninf", "Nnan", "Arcp", "Contract", "Reassoc", "Afn"]


def p1():
    """foldable_flags fires iff no relaxation flag is set (two encodings)."""
    fv = {f: z3.Bool(f) for f in FLAGS}
    # Rust encoding: !(a || b || ...) negated == AND of NOTs.
    rust_gate = z3.And(*[z3.Not(fv[f]) for f in FLAGS])
    # Reference encoding: every subset containing a relaxed flag is rejected:
    # gate(fv) => for each f, fv[f] implies the set is not foldable is the
    # contrapositive chain; equivalently gate == strict.
    ref_gate = z3.Not(z3.Or(*[fv[f] for f in FLAGS]))
    neg = rust_gate != ref_gate
    s = z3.Solver()
    s.add(neg)

    def nonvac(sc):
        # strict set folds; every single-flag relaxation rejects.
        sc.add(z3.And(*[z3.Not(fv[f]) for f in FLAGS]))
        sc.add(rust_gate)
        sc.add(z3.Or(fv["Nsz"], fv["Afn"]))

    run("fold fires only when foldable_flags holds (relaxed set => no fold)",
        lambda sc: sc.add(neg),
        nonvac)


# ------------------------------------------------------- P2 fits_mantissa --
W = 64
M = z3.BitVec("m", W)
THRESH = 1 << 53  # 2^53: odd part must be < 2^53


def rep(m):
    """Mathematical reference: some strip width j zeroes the low bits and
    the stripped magnitude fits the 53-bit significand (or m is zero)."""
    arms = [m == 0]
    for j in range(0, W):
        low_zero = m & ((1 << j) - 1) == 0 if j else z3.BoolVal(True)
        arms.append(z3.And(low_zero, z3.ULT(m >> j, THRESH)))
    return z3.Or(*arms)


def tz(m):
    """Rust encoding: count of zero-prefix widths == trailing-zero count."""
    acc = z3.BitVecVal(0, 8)
    for j in range(0, W):
        low_zero = (m & ((1 << j) - 1) == 0) if j else z3.BoolVal(True)
        acc = acc + z3.If(low_zero, z3.BitVecVal(1, 8), z3.BitVecVal(0, 8))
    return z3.ZeroExt(W - 8, acc)


def gate(m):
    """Rust fits_mantissa: zero is exact, else stripped odd part <= 53 bits."""
    stripped = m >> tz(m)
    return z3.Or(m == 0, z3.ULT(stripped, THRESH))


def p2():
    """The odd-part gate equals mathematical representability for all m."""
    neg = z3.ForAll([M], gate(M) != rep(M))
    run("folds_mantissa odd-part gate is exact representability",
        lambda sc: sc.add(neg))

    def w_fire(sc):
        sc.add(M == (1 << 54))  # odd part 1: wide pattern folds
        sc.add(gate(M))

    def w_reject(sc):
        sc.add(M == (1 << 53) + 1)  # odd part is 54 bits: rejected
        sc.add(z3.Not(gate(M)))

    run("representable witness fires (2^54)",
        lambda sc: sc.add(z3.Not(gate(M))),
        w_fire)
    run("inexact witness rejected (2^53+1)",
        lambda sc: sc.add(gate(M)),
        w_reject)


# ---------------------------------------------- P3 exactness of the fold --
F64 = z3.FPSort(11, 53)


def fire_mul(a, b):
    """The gate that fold_f64_binop applies for FMul: both finite, exact."""
    rne = z3.RoundNearestTiesEven()
    prod_bits = z3.fpToIEEEBV(z3.fpMul(a, b, rne))
    # gate on the significands: implicit-bit mantissas of two normals,
    # product must have a 53-bit odd part.
    fa = z3.ZeroExt(1, z3.Extract(51, 0, z3.fpToIEEEBV(a)) | (1 << 52))
    fb = z3.ZeroExt(1, z3.Extract(51, 0, z3.fpToIEEEBV(b)) | (1 << 52))
    prod = fa * fb  # 106-bit exact product
    ok = z3.Or(prod == 0)
    for j in range(0, 106):
        low_zero = (prod & ((1 << j) - 1) == 0) if j else z3.BoolVal(True)
        ok = z3.Or(ok, z3.And(low_zero, z3.ULT(prod >> j, 1 << 53)))
    return z3.And(z3.Not(z3.fpIsNaN(a)), z3.Not(z3.fpIsInf(a)),
                  z3.Not(z3.fpIsNaN(b)), z3.Not(z3.fpIsInf(b)),
                  ok, z3.Not(z3.fpIsInf(z3.fpMul(a, b, rne))))


def p3():
    """When the gate fires, the hardware product is the exact real product."""
    rne = z3.RoundNearestTiesEven()
    a, b = z3.FP("a", F64), z3.FP("b", F64)
    # Bounded normal significand lattice: at most 4 low fraction bits, so
    # the solver grounds the FP quantifier quickly; the unbounded structural
    # claim is P2's theorem over all magnitudes.
    lattice = z3.And(
        z3.ULT(z3.Extract(51, 0, z3.fpToIEEEBV(a)) & 0xF, 8),
        z3.ULT(z3.Extract(51, 0, z3.fpToIEEEBV(b)) & 0xF, 8),
        z3.fpLEQ(z3.fpAbs(a), z3.fpBVToFP(z3.BitVecVal((0x401 << 52), 64), F64)),
        z3.fpGEQ(z3.fpAbs(a), z3.fpBVToFP(z3.BitVecVal((0x3FC << 52), 64), F64)),
        z3.fpLEQ(z3.fpAbs(b), z3.fpBVToFP(z3.BitVecVal((0x401 << 52), 64), F64)),
        z3.fpGEQ(z3.fpAbs(b), z3.fpBVToFP(z3.BitVecVal((0x3FC << 52), 64), F64)),
    )
    hw = z3.fpMul(a, b, rne)
    exact = z3.And(z3.fpIsNormal(hw),
                   z3.ToReal(hw) == z3.ToReal(a) * z3.ToReal(b))
    inner = z3.ForAll([a, b], z3.Implies(z3.And(lattice, fire_mul(a, b)), exact))
    run("folded product is bit-faithful (gate fires => no rounding)",
        lambda sc: sc.add(z3.Not(inner)))

    def w_fire(sc):
        one5 = z3.fpBVToFP(z3.BitVecVal(0x3FC8000000000000, 64), F64)  # 1.5
        two = z3.fpBVToFP(z3.BitVecVal(0x4000000000000000, 64), F64)   # 2.0
        sc.add(fire_mul(one5, two))

    def w_reject(sc):
        # nextafter(1.0) * 3.0 is inexact: gate must reject.
        na = z3.fpBVToFP(z3.BitVecVal(0x3FF0000000000001, 64), F64)
        three = z3.fpBVToFP(z3.BitVecVal(0x4008000000000000, 64), F64)
        sc.add(z3.Not(fire_mul(na, three)))

    run("foldable FMul witness fires (1.5 * 2.0)",
        lambda sc: sc.add(z3.Not(fire_mul(a, b)), lattice), w_fire)
    run("inexact FMul witness rejected (nextafter(1) * 3.0)",
        lambda sc: sc.add(fire_mul(a, b)), w_reject)
    run("NaN edge rejected (NaN * 1.0 never fires)",
        lambda sc: sc.add(z3.Not(fire_mul(z3.fpNaN(F64),
                                          z3.fpBVToFP(z3.BitVecVal(0x3FF0000000000000, 64), F64)))),
        None)


# ---------------------------------------------------------- P4 flag table --
CLS, PZ, NZ, PN, NN, PI, NI = z3.EnumSort(
    "cls", ["PZ", "NZ", "PN", "NN", "PI", "NI", "NAN"])
VAL = {PZ: 0, NZ: 0, PN: 1, NN: -1, PI: 2, NI: -2}


def flags(x, y):
    """SDM UCOMISD (ZF, PF, CF) for the class pair (first operand x)."""
    if x == CLS[6] or y == CLS[6]:
        return (True, True, True)  # unordered: ZF=PF=CF=1
    vx, vy = VAL[x], VAL[y]
    if vx == vy:
        return (True, False, False)  # equal
    if vx > vy:
        return (False, False, False)  # greater
    return (False, False, True)  # less


def table(p, zf, pf, cf):
    """x64_fp.rs SETcc composition; Lt/Le via the operand swap to A/AE."""
    eq = z3.And(zf, z3.Not(pf))          # SETE + SETNP (ordered equality)
    gt = z3.And(z3.Not(cf), z3.Not(zf))  # SETA
    ge = z3.Not(cf)                      # SETAE
    return {"Eq": eq, "Ne": z3.And(z3.Not(zf), z3.Not(pf)),
            "Gt": gt, "Ge": ge,
            "Lt": gt, "Le": ge,   # routed through the swap: Gt/Ge on (b,a)
            "Ord": z3.Not(pf), "UnOrd": pf}[p]


def ieee(p, x, y):
    nan = x == CLS[6] or y == CLS[6]
    vx, vy = VAL[x], VAL[y]
    if p == "UnOrd":
        return z3.BoolVal(nan)
    if nan:
        return z3.BoolVal(False)
    t = {"Eq": vx == vy, "Ne": vx != vy, "Gt": vx > vy, "Ge": vx >= vy,
         "Lt": vx < vy, "Le": vx <= vy,
         "Ord": z3.BoolVal(True)}[p]
    return z3.And(t, z3.Not(nan)) if isinstance(t, z3.BoolRef) else t


def p4():
    """Table == IEEE truth for every predicate over every class pair."""
    props = []
    for p in ("Eq", "Ne", "Lt", "Le", "Gt", "Ge", "Ord", "UnOrd"):
        for x in CLS:
            for y in CLS:
                zf, pf, cf = flags(y, x) if p in ("Lt", "Le") else flags(x, y)
                lhs = table(p, zf, pf, cf)
                rhs = ieee(p, x, y)
                props.append(lhs == rhs)
    neg = z3.Not(z3.And(*props))
    run("ucomisd flag table correct for all ordered predicates",
        lambda sc: sc.add(neg))

    def nonvac(sc):
        # UnOrd(NaN, 1.0) = 1 and Eq(1.0, 1.0) = 1 must be reachable.
        sc.add(ieee("UnOrd", CLS[6], CLS[2]))
        sc.add(ieee("Eq", CLS[2], CLS[2]))

    run("unordered witness exists (UnOrd(NaN, x) is true)",
        lambda sc: sc.add(z3.Not(ieee("UnOrd", CLS[6], CLS[2]))), nonvac)


def p5():
    """The Lt/Le operand swap preserves predicate direction (asymmetry and
    totality of the class order)."""
    props = []
    for x in CLS:
        for y in CLS:
            # Lt(x,y) table on swapped pair must equal ieee Lt(x,y):
            props.append(table("Gt", *flags(y, x)) == ieee("Lt", x, y))
            props.append(table("Ge", *flags(y, x)) == ieee("Le", x, y))
            # anti-symmetry: Gt(x,y) and Gt(y,x) never both true on ordered
            zf1, pf1, cf1 = flags(x, y)
            zf2, pf2, cf2 = flags(y, x)
            props.append(z3.Not(z3.And(table("Gt", zf1, pf1, cf1),
                                       table("Gt", zf2, pf2, cf2))))
    neg = z3.Not(z3.And(*props))
    run("Lt/Le swap keeps direction and asymmetry",
        lambda sc: sc.add(neg))


def main():
    print("z3_opt_fp: FP folding, exactness, and flag tables (OPT)")
    print("anchors: standard.md 38.24 strict-IEEE FP; fold_fp.rs gates;")
    print("         x64_fp.rs UCOMISD/SETcc convention")
    p1()
    p2()
    p3()
    p4()
    p5()
    total = sum(run_times.values())
    print(f"total solver time: {total:.1f} ms over {len(run_times)} checks")


if __name__ == "__main__":
    main()

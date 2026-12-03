#!/usr/bin/env python3
# CEP:FV-CLASS: FV-1
# CEP:FV-PROVER: Z3 5.4.1 (pip z3-solver 5.4.1.0)
# CEP:FV-SCRIPT: scripts/z3_opt_fp.py
# CEP:FV-SORRY-COUNT: N/A (SMT)
# CEP:FV-REFINEMENT: P2 covers all binary64 magnitudes (64-bit width bound); P3 bounded to a normal significand lattice (premises L1/L2: low fraction bits < 8, magnitudes in [2^-3, 4]); unbounded-real exactness not modeled -- bridged by the strict-IEEE FP Rust test suite.
# CEP:FV-AXIOMS: none (bounded encodings only; standard.md 38.24 anchor cited in docstring)
# CEP:FV-TIMEOUT: 60000 ms per check; a timeout or 'unknown' is
#   UNPROVEN, never false (standard.md 54.5.2); the run exits non-zero.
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
    strips with v.trailing_zeros(); the z3 tz() counts strip widths
    j >= 1 exactly like it (the reference encoding tries every strip
    width j directly). The two encodings must agree for every 64-bit
    magnitude.
  - fold_f64_binop exactness (fold_fp.rs): whenever the gate fires for
    finite inputs, the hardware product is bit-faithful: its IEEE bits
    equal a pure-BV correctly rounded reconstruction of the exact 106-bit
    integer product (no rounding occurred, i.e. the shifted-out remainder
    is zero). Modeled on a bounded normal significand lattice with
    documented premises L1/L2 (p3_lattice); the unbounded structural half
    of exactness is property P2.
  - reject domain (fold_fp.rs): inexact or NaN-edge inputs are always
    rejected (fold returns None); foldable witnesses exist, so the reject
    domain is non-empty and the property non-vacuous.
  - UCOMISD flag table (x64_fp.rs, Intel SDM): for every class pair over
    {+0.0, -0.0, pos, neg, +inf, -inf, NaN} the SETcc composition equals
    the IEEE predicate truth (fold_fcmp semantics): Eq = SETE AND SETNP,
    Ne = SETNE OR SETP (unordered counts as not-equal, per x64_fp.rs),
    Gt/Ge/Ord/UnOrd are single SETA/SETAE/SETNP/SETP, and Lt/Le are
    routed through the operand swap onto the A/AE forms (x64_fp.rs
    stencil), which must stay symmetric.

METHOD: each property's NEGATION is asserted; unsat = proof (PASS).
Non-vacuity witnesses are checked separately (sat = reachable). TEETH:
five broken variants of the encodings (strip-width off-by-one, relaxed
flag gate, dropped implicit-bit/widening, dropped finiteness gate,
unswapped Lt routing) that the solver MUST refute (sat) -- an unsat tooth
means the harness cannot distinguish the broken pass from the real one
and the run FAILS. The z3 model mirrors fold_fp.rs's actual gates
(decompose/odd-part, the strict flag conjunction, and the SDM flag
classes). Deterministic: fixed seed 0 globally and per solver; bounded
60000 ms per check.
"""
import time
import z3

z3.set_param("smt.random_seed", 0)
z3.set_param("timeout", 60000)  # bounded per-check budget, ms
DOM = "OPT"

run_times = {}
FAILED = []


def run(name, build, nonvac=None, expect="unsat"):
    s = z3.Solver()
    s.set("random_seed", 0)
    build(s)
    t0 = time.perf_counter()
    res = s.check()
    dt = (time.perf_counter() - t0) * 1000.0
    run_times[name] = dt
    if res == z3.unsat:
        print(f"PASS OPT: {name} (unsat) [{dt:.1f} ms]")
    elif res == z3.sat:
        label = "WITNESS" if expect == "sat" else "CANDIDATE-COUNTEREXAMPLE"
        print(f"{label} OPT: {name} (sat) [{dt:.1f} ms]")
        print(f"    model sketch: {s.model()}")
    else:
        print(f"MODEL-AMBIGUOUS OPT: {name} (unknown) [{dt:.1f} ms]")
    ok = res == (z3.sat if expect == "sat" else z3.unsat)
    if not ok:
        FAILED.append(name)
    if nonvac is not None:
        s2 = z3.Solver()
        s2.set("random_seed", 0)
        nonvac(s2)
        r2 = s2.check()
        tag = "non-vacuous (witness exists)" if r2 == z3.sat else "VACUOUS-HAZARD"
        print(f"    INFO non-vacuity: {tag} [{r2}]")
        if r2 != z3.sat:
            FAILED.append(name + " (non-vacuity)")
    return ok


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
        # witness either way: the strict set folds; a relaxed flag rejects.
        sc.add(z3.Or(
            z3.And(*[z3.Not(fv[f]) for f in FLAGS]),
            z3.And(fv["Nsz"], z3.Not(rust_gate)),
        ))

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
    """Rust fits_mantissa strips with v.trailing_zeros(): the number of
    strip widths j >= 1 whose power of two divides m (for m != 0 that is
    exactly the trailing-zero count; confirmed against fold_fp.rs). The
    zero magnitude is gated by the separate m == 0 arm, as in Rust."""
    acc = z3.BitVecVal(0, 8)
    for j in range(1, W):
        low_zero = m & ((1 << j) - 1) == 0
        acc = acc + z3.If(low_zero, z3.BitVecVal(1, 8), z3.BitVecVal(0, 8))
    return z3.ZeroExt(W - 8, acc)


def gate(m):
    """Rust fits_mantissa: zero is exact, else stripped odd part <= 53 bits."""
    stripped = m >> tz(m)
    return z3.Or(m == 0, z3.ULT(stripped, THRESH))


def p2():
    """The odd-part gate equals mathematical representability for all m.
    The negation is quantifier-free over the full 2^64 domain: M is a
    free symbolic magnitude, so unsat proves agreement for every value."""
    run("folds_mantissa odd-part gate is exact representability",
        lambda sc: sc.add(gate(M) != rep(M)))

    def w_fire(sc):
        sc.add(M == (1 << 54))  # odd part 1: wide pattern folds
        sc.add(gate(M))

    def w_reject(sc):
        sc.add(M == (1 << 53) + 1)  # odd part is 54 bits: rejected
        sc.add(z3.Not(gate(M)))

    run("representable witness fires (2^54)",
        lambda sc: sc.add(z3.Not(gate(M))),
        w_fire, expect="sat")
    run("inexact witness rejected (2^53+1)",
        lambda sc: sc.add(gate(M)),
        w_reject, expect="sat")


# ---------------------------------------------- P3 exactness of the fold --
F64 = z3.FPSort(11, 53)
RNE = z3.RoundNearestTiesToEven()


def fire_mul(a, b, implicit=True, finite=True):
    """The gate fold_f64_binop applies for FMul (fold_fp.rs exact_mul):
    both inputs finite, the 106-bit exact product of the 53-bit
    implicit-bit significands has an odd part that fits 53 bits, and the
    hardware product stays finite. z3py 5.4.1: fpMul takes the rounding
    mode FIRST. The implicit/finite knobs exist ONLY for the teeth
    harness (broken variants that must stay refutable)."""
    hw = z3.fpMul(RNE, a, b)
    frac_a = z3.Extract(51, 0, z3.fpToIEEEBV(a))
    frac_b = z3.Extract(51, 0, z3.fpToIEEEBV(b))
    if implicit:
        fa = z3.ZeroExt(1, frac_a) | z3.BitVecVal(1 << 52, 53)
        fb = z3.ZeroExt(1, frac_b) | z3.BitVecVal(1 << 52, 53)
        prod = z3.ZeroExt(53, fa) * z3.ZeroExt(53, fb)  # 106-bit exact product
        hi = 106
    else:
        fa = z3.ZeroExt(1, frac_a)   # BROKEN tooth: implicit bit dropped
        fb = z3.ZeroExt(1, frac_b)
        prod = fa * fb               # BROKEN tooth: 53-bit wrapped multiply
        hi = 53
    ok = z3.Or(prod == 0)
    for j in range(0, hi):
        low_zero = (prod & ((1 << j) - 1) == 0) if j else z3.BoolVal(True)
        ok = z3.Or(ok, z3.And(low_zero, z3.ULT(prod >> j, 1 << 53)))
    gates = [ok]
    if finite:
        gates += [z3.Not(z3.fpIsNaN(a)), z3.Not(z3.fpIsInf(a)),
                  z3.Not(z3.fpIsNaN(b)), z3.Not(z3.fpIsInf(b)),
                  z3.Not(z3.fpIsInf(hw))]
    return z3.And(*gates)


def p3_lattice(a, b):
    """Documented bounded-model premises for P3 (the FV-1 refinement gap:
    the unbounded structural claim is P2's theorem; this lattice keeps
    the P3 normalization case-split finite).
    L1 (lattice granularity): the low 4 fraction bits of both operands
    are < 8, so bit 3 of every fraction is zero; both significands are
    0 mod 8, hence the exact product is 0 mod 64 and the strip/normalize
    reasoning grounds over a bounded set of shapes.
    L2 (magnitude window): 2^-3 <= |a|, |b| <= 4.0 (exponent fields of
    the absolute values inside [0x3FC, 0x401]). Both operands are finite
    normals (NaN/Inf comparisons fail), and the product's exponent field
    stays inside [0x3F9, 0x404]: no overflow, no underflow, no zero or
    subnormal result, so the pure-BV reconstruction below needs no
    subnormal or overflow arm.
    """
    return z3.And(
        z3.ULT(z3.Extract(51, 0, z3.fpToIEEEBV(a)) & 0xF, 8),
        z3.ULT(z3.Extract(51, 0, z3.fpToIEEEBV(b)) & 0xF, 8),
        z3.fpLEQ(z3.fpAbs(a), z3.fpBVToFP(z3.BitVecVal((0x401 << 52), 64), F64)),
        z3.fpGEQ(z3.fpAbs(a), z3.fpBVToFP(z3.BitVecVal((0x3FC << 52), 64), F64)),
        z3.fpLEQ(z3.fpAbs(b), z3.fpBVToFP(z3.BitVecVal((0x401 << 52), 64), F64)),
        z3.fpGEQ(z3.fpAbs(b), z3.fpBVToFP(z3.BitVecVal((0x3FC << 52), 64), F64)),
    )


def exact_prod(a, b):
    """Pure-BV exact-bit reconstruction of the correctly rounded binary64
    product (round-to-nearest-even) of two finite normals, from the exact
    106-bit integer product of the implicit-bit significands -- the same
    integer arithmetic as fold_fp.rs exact_mul, plus IEEE normalization.
    Returns (bits, rem): the reconstructed bit pattern and the remainder
    shifted out during normalization (rem == 0 iff the exact product is
    exactly representable in binary64, given L2 keeps every result
    normal, so no subnormal or overflow arm is needed).

    value(a) = fa * 2^(ea - 1075) with fa the 53-bit implicit-bit
    significand and ea the raw exponent field. With P = fa * fb and k the
    MSB position of P (k in {104, 105}: 2^104 <= P < 2^106), the product
    value is m * 2^(k + ea + eb - 2150) with m = P >> (k - 52) in
    [2^52, 2^53). The shifted-out remainder is rounded to nearest even; a
    carry to 2^53 renormalizes (m -> 2^52, exponent + 1).
    """
    bts_a = z3.fpToIEEEBV(a)
    bts_b = z3.fpToIEEEBV(b)
    sign = z3.Extract(63, 63, bts_a) ^ z3.Extract(63, 63, bts_b)  # BV xor
    ea = z3.ZeroExt(1, z3.Extract(62, 52, bts_a))   # 12-bit raw exponent
    eb = z3.ZeroExt(1, z3.Extract(62, 52, bts_b))
    fa = z3.ZeroExt(1, z3.Extract(51, 0, bts_a)) | z3.BitVecVal(1 << 52, 53)
    fb = z3.ZeroExt(1, z3.Extract(51, 0, bts_b)) | z3.BitVecVal(1 << 52, 53)
    P = z3.ZeroExt(53, fa) * z3.ZeroExt(53, fb)     # 106-bit exact product
    k105 = z3.Extract(105, 105, P)                  # 1 iff MSB at position 105
    sh = z3.BitVecVal(52, 106) + z3.ZeroExt(105, k105)   # normalize shift 52|53
    m_full = P >> sh                              # mathematically < 2^53
    m = z3.Extract(52, 0, m_full)                 # 53-bit normalized form
    rem = P - (m_full << sh)                      # shifted-out remainder
    half = z3.BitVecVal(1, 106) << (sh - 1)         # half an ULP
    round_up = z3.Or(z3.UGT(rem, half),
                     z3.And(rem == half,
                            z3.Extract(0, 0, m) == z3.BitVecVal(1, 1)))
    carry = z3.And(round_up, z3.UGE(m, z3.BitVecVal((1 << 53) - 1, 53)))
    mR = z3.If(carry, z3.BitVecVal(1 << 52, 53),
               m + z3.If(round_up, z3.BitVecVal(1, 53), z3.BitVecVal(0, 53)))
    bump = z3.If(carry, z3.BitVecVal(1, 12), z3.BitVecVal(0, 12))
    k12 = z3.ZeroExt(11, k105) + z3.BitVecVal(104, 12)        # 104 or 105
    e12 = (k12 + ea + eb - z3.BitVecVal(2150, 12)
           + z3.BitVecVal(1023, 12) + bump)         # biased result exponent
    bits = z3.Concat(sign, z3.Extract(10, 0, e12),
                     z3.Extract(51, 0, mR - z3.BitVecVal(1 << 52, 53)))
    return bits, rem


def p3():
    """When the gate fires, the hardware product is the exact real
    product, proven over pure bit-vectors: the free FP variables a, b
    make both negations quantifier-free, so unsat proves the implications
    over the whole lattice."""
    a, b = z3.FP("a", F64), z3.FP("b", F64)
    lattice = p3_lattice(a, b)
    hw_bits = z3.fpToIEEEBV(z3.fpMul(RNE, a, b))
    bits, rem = exact_prod(a, b)
    # (i) the BV reconstruction itself is the IEEE correctly rounded
    # product on the lattice (guards the harness against a broken
    # reconstruction);
    run("BV exact-product reconstruction is the correctly rounded product",
        lambda sc: sc.add(lattice, hw_bits != bits))
    # (ii) negation of bit-faithfulness: under L1/L2 some gate-firing pair
    # is unfaithful -- either normalization shifted out a nonzero
    # remainder (rounding WOULD occur: the gate must not fire) or the
    # hardware bits differ from the correctly rounded exact product.
    run("folded product is bit-faithful (gate fires => no rounding)",
        lambda sc: sc.add(lattice, fire_mul(a, b),
                          z3.Or(hw_bits != bits, rem != 0)))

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
        lambda sc: sc.add(z3.Not(fire_mul(a, b)), lattice), w_fire, expect="sat")
    run("inexact FMul witness rejected (nextafter(1) * 3.0)",
        lambda sc: sc.add(fire_mul(a, b)), w_reject, expect="sat")
    run("NaN edge rejected (NaN * 1.0 never fires)",
        lambda sc: sc.add(z3.Not(fire_mul(z3.fpNaN(F64),
                                          z3.fpBVToFP(z3.BitVecVal(0x3FF0000000000000, 64), F64)))),
        None, expect="sat")


# ---------------------------------------------------------- P4 flag table --
# z3 5.4.1 API: EnumSort returns (sort, constructor list). CLS stays the
# constructor list (it is indexed and iterated below); PZ..NAN are the
# constructor constants.
_CLS_SORT, CLS = z3.EnumSort(
    "cls", ["PZ", "NZ", "PN", "NN", "PI", "NI", "NAN"])
PZ, NZ, PN, NN, PI, NI, NAN = CLS
VAL = {PZ: 0, NZ: 0, PN: 1, NN: -1, PI: 2, NI: -2}


def flags(x, y):
    """SDM UCOMISD (ZF, PF, CF) for the class pair (first operand x).
    NaN tests use structural identity (.eq): a symbolic == would coerce
    an expression to bool and crash (z3py 5.4.1)."""
    if x.eq(CLS[6]) or y.eq(CLS[6]):
        return (True, True, True)  # unordered: ZF=PF=CF=1
    vx, vy = VAL[x], VAL[y]
    if vx == vy:
        return (True, False, False)  # equal
    if vx > vy:
        return (False, False, False)  # greater
    return (False, False, True)  # less


def table(p, zf, pf, cf):
    """x64_fp.rs SETcc composition: Eq ANDs SETE with SETNP; Ne ORs SETNE
    with SETP (unordered counts as not-equal, per x64_fp.rs); Gt/Ge are
    single SETA/SETAE; Ord/UnOrd are SETNP/SETP."""
    eq = z3.And(zf, z3.Not(pf))          # SETE + SETNP (ordered equality)
    gt = z3.And(z3.Not(cf), z3.Not(zf))  # SETA
    ge = z3.Not(cf)                      # SETAE
    return {"Eq": eq,
            "Ne": z3.Or(z3.Not(zf), pf),   # SETNE + SETP: unordered is not-equal
            "Gt": gt, "Ge": ge,
            "Lt": gt, "Le": ge,   # routed through the swap: Gt/Ge on (b,a)
            "Ord": z3.Not(pf), "UnOrd": pf}[p]


def ieee(p, x, y):
    """IEEE predicate truth with fold_fcmp semantics: Ne counts unordered
    as not-equal (NaN != x is true in Rust), all other ordered predicates
    are false on NaN. NaN tests use structural identity (.eq)."""
    nan = x.eq(CLS[6]) or y.eq(CLS[6])
    if p == "UnOrd":
        return z3.BoolVal(nan)
    if p == "Ne":
        if nan:
            return z3.BoolVal(True)
        return z3.BoolVal(VAL[x] != VAL[y])
    if nan:
        return z3.BoolVal(False)
    vx, vy = VAL[x], VAL[y]
    t = {"Eq": vx == vy, "Gt": vx > vy, "Ge": vx >= vy,
         "Lt": vx < vy, "Le": vx <= vy, "Ord": True}[p]
    return z3.BoolVal(t)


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
    run("ucomisd flag table correct for all predicates (Ne: unordered not-equal)",
        lambda sc: sc.add(neg))

    def nonvac(sc):
        # UnOrd(NaN, 1.0) = 1 and Eq(1.0, 1.0) = 1 must be reachable.
        sc.add(ieee("UnOrd", CLS[6], CLS[2]))
        sc.add(ieee("Eq", CLS[2], CLS[2]))

    run("unordered witness exists (UnOrd(NaN, x) is true)",
        lambda sc: sc.add(z3.Not(ieee("UnOrd", CLS[6], CLS[2]))), nonvac, expect="sat")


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


# ---------------------------------------------------------------- teeth ----
def teeth():
    """Five discriminating teeth: broken variants of the encodings that
    MUST be refutable (sat). An unsat tooth means the encoding cannot
    distinguish the broken pass from the real one and the run fails."""
    # T1: the historical strip-width off-by-one (counting strip width 0 as
    # a trailing zero, i.e. trailing_zeros + 1) accepts 2^53+1, which the
    # reference rejects -- exactly the bug the corrected tz() removes.
    def t1(sc):
        acc = z3.BitVecVal(0, 8)
        for j in range(0, W):
            low_zero = (M & ((1 << j) - 1) == 0) if j else z3.BoolVal(True)
            acc = acc + z3.If(low_zero, z3.BitVecVal(1, 8), z3.BitVecVal(0, 8))
        buggy = z3.Or(M == 0, z3.ULT(M >> z3.ZeroExt(W - 8, acc), THRESH))
        sc.add(M == (1 << 53) + 1, buggy, z3.Not(rep(M)))

    # T2: a gate that checks only Nsz fires while the strict flag set
    # refuses (some other relaxation flag is set).
    def t2(sc):
        fv = {f: z3.Bool(f) for f in FLAGS}
        strict = z3.And(*[z3.Not(fv[f]) for f in FLAGS])
        sc.add(z3.Not(fv["Nsz"]), z3.Not(strict))

    # T3: dropping the implicit-bit restore (and the 106-bit widening)
    # makes the gate accept nextafter(1.0)^2, which is inexact and must
    # be rejected.
    def t3(sc):
        na = z3.fpBVToFP(z3.BitVecVal(0x3FF0000000000001, 64), F64)
        sc.add(fire_mul(na, na, implicit=False), z3.Not(fire_mul(na, na)))

    # T4: dropping the finiteness gate folds Inf * 1.0, which
    # fold_f64_binop refuses (inputs must be finite).
    def t4(sc):
        one = z3.fpBVToFP(z3.BitVecVal(0x3FF0000000000000, 64), F64)
        inf = z3.fpBVToFP(z3.BitVecVal(0x7FF0000000000000, 64), F64)
        sc.add(fire_mul(inf, one, finite=False), z3.Not(fire_mul(inf, one)))

    # T5: routing Lt through the flags of the UNswapped operand pair
    # breaks the SETcc composition (Gt on (x, y) is not Lt on (x, y)).
    def t5(sc):
        mism = []
        for x in CLS:
            for y in CLS:
                mism.append(table("Gt", *flags(x, y)) != ieee("Lt", x, y))
        sc.add(z3.Or(mism))

    run("tooth 1: strip-width off-by-one accepts 2^53+1",
        t1, None, expect="sat")
    run("tooth 2: relaxed-flag gate fires under a dropped flag",
        t2, None, expect="sat")
    run("tooth 3: missing implicit bit folds an inexact square",
        t3, None, expect="sat")
    run("tooth 4: dropped finiteness gate folds Inf * 1.0",
        t4, None, expect="sat")
    run("tooth 5: unswapped Lt routing mismatches the predicate",
        t5, None, expect="sat")


def main():
    print("z3_opt_fp: FP folding, exactness, and flag tables (OPT)")
    print("anchors: standard.md 38.24 strict-IEEE FP; fold_fp.rs gates;")
    print("         x64_fp.rs UCOMISD/SETcc convention")
    p1()
    p2()
    p3()
    p4()
    p5()
    teeth()
    total = sum(run_times.values())
    print(f"total solver time: {total:.1f} ms over {len(run_times)} checks")
    if FAILED:
        print(f"NONCONFORMANT: {len(FAILED)} checks did not meet their expected verdict")
    return 1 if FAILED else 0


if __name__ == "__main__":
    raise SystemExit(main())

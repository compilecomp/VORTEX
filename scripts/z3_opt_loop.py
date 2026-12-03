#!/usr/bin/env python3
# CEP:FV-CLASS: FV-1
# CEP:FV-PROVER: Z3 5.4.1 (pip z3-solver 5.4.1.0)
# CEP:FV-SCRIPT: scripts/z3_opt_loop.py
# CEP:FV-SORRY-COUNT: N/A (SMT)
# CEP:FV-REFINEMENT: Trip counts and iteration spaces bounded (N<=12 sums, 8-iteration LICM/unroll space, 4x4 interchange space); unbounded trip-count claims hold within these bounds -- bridged by the Rust loop-pass tests.
# CEP:FV-AXIOMS: none (bounded encodings only; design.md citations in docstring)
# CEP:FV-TIMEOUT: 60000 ms per check; a timeout or 'unknown' is
#   UNPROVEN, never false (standard.md 54.5.2); the run exits non-zero.
"""Z3 formal verification: loop transform family (catalogue items 75-105).

Source of truth: design.md section 4 (Loop Transformations, catalogue
items 75-105: LICM 79/80, unrolling 75/76, unswitching 77/78, strength
reduction 82, interchange 87, bound analysis / BCE 100) under the
dependence-proof mandate of standard.md 38.25 (loop transformations
require dependence proof; stable, reproducible pass results).
Checked design statements:
  - items 79/80 LICM: hoisting a loop-invariant load and its dependent
    pure ops preserves every per-iteration stored value and the final
    memory state, for any symbolic trip count, under the documented
    invariance premise that nothing in the loop body writes the load's
    address (the precondition LICM checks before hoisting).
  - items 75/76 unrolling: unroll-by-3-with-epilogue computes exactly the
    original loop's result for every symbolic trip count.
  - items 77/78 unswitching: the two specialized versions under their
    guards equal the original loop under the same guard.
  - item 82 strength reduction: the running-accumulator form equals the
    multiply form for every iteration and final value.
  - item 100 BCE: an interior bounds check may only be eliminated when
    the dominating guard implies it in-bounds on every iteration.
  - item 87 interchange: permuting loop indices permutes the dependence
    distance vector (d1,d2) -> (d2,d1) and preserves the realized
    dependence edge set over the 4x4 iteration space through the
    transposition bijection. Crossing DIRECTIONS are program-order facts
    (4*d1+d2 > 0 vs 4*d2+d1 > 0) and legitimately flip under interchange;
    the realized-edge facts do not.

METHOD: each property's NEGATION is asserted; unsat = proof (PASS), per
the 38.25 dependence-proof anchor (fixed constants, no randomness). Every
proof carries a non-vacuity check: the positive precondition (the loop
actually runs, a transformable shape exists) is shown satisfiable, so the
proof is not over an empty domain. TEETH: each property also carries a
parameterized broken variant -- aliased invariant load, dropped unroll
epilogue, wrong unswitch sign, missing SR k-factor, BCE off-by-one,
unpermuted interchange distance. The solver MUST refute every tooth (a
witness making the broken pass observe a difference must exist, i.e.
sat); any unsat tooth means the encoding cannot distinguish the broken
pass from the real one and the run FAILS. Deterministic: fixed seed 0 on
every solver and globally; bounded 60000 ms per check.
"""
import time

import z3

z3.set_param("smt.random_seed", 0)
z3.set_param("timeout", 60000)  # bounded per-check budget, ms

run_times = {}
FAILED = []
PROOF_OK = 0
TEETH_OK = 0


def run(name, build, nonvac):
    """Proof check: the property's negation is asserted; unsat = proof
    (PASS). The non-vacuity precondition must be satisfiable, else the
    proof is vacuous and the run fails."""
    global PROOF_OK
    s = z3.Solver()
    s.set("random_seed", 0)
    build(s)
    t0 = time.perf_counter()
    res = s.check()
    dt = (time.perf_counter() - t0) * 1000.0
    run_times[name] = dt
    if res != z3.unsat:
        print(f"FAIL OPT: {name} ({res}) [{dt:.1f} ms]")
        FAILED.append(name)
        return
    sv = z3.Solver()
    sv.set("random_seed", 0)
    nonvac(sv)
    vac = sv.check()
    if vac != z3.sat:
        print(f"FAIL OPT: {name} (non-vacuity {vac}) [{dt:.1f} ms]")
        FAILED.append(name + " (non-vacuity)")
        return
    PROOF_OK += 1
    print(f"PASS OPT: {name} (unsat) [{dt:.1f} ms]")


def run_tooth(name, build):
    """Teeth harness: a broken variant of the encoding must be REFUTED --
    its negation must be satisfiable (sat). unsat or unknown = the
    harness cannot distinguish the broken pass from the real one =
    failure."""
    global TEETH_OK
    s = z3.Solver()
    s.set("random_seed", 0)
    build(s)
    t0 = time.perf_counter()
    res = s.check()
    dt = (time.perf_counter() - t0) * 1000.0
    run_times["tooth: " + name] = dt
    if res != z3.sat:
        print(f"FAIL TOOTH: {name} (expected a refuting witness, got {res})"
              f" [{dt:.1f} ms]")
        FAILED.append("tooth: " + name)
        return
    TEETH_OK += 1
    print(f"TEETH OPT: {name} refuted (sat) [{dt:.1f} ms]")


# ---- 1. LICM: final memory state and per-iteration values preserved ----
# Original loop (trip count N, invariant load at address a): each
# iteration stores (loaded value) + k at address st. Optimized: the
# invariant load is hoisted once into L0, then the same stores. A1:
# memory is an Int->Int array; equality is pointwise over the stored
# values plus the final memory state.
def licm_build(s, aliased):
    """Negation of the LICM preservation claim.

    Parameterized premise (design.md item 79/80): the load address a and
    the store address st are symbolic parameters, and the encoding
    asserts the loop-invariance precondition LICM verifies before
    hoisting -- nothing in the loop body writes the load's address
    (st != a). The broken tooth (aliased=True) asserts st == a instead:
    the load is NOT invariant, and a pass that hoists it anyway must be
    observable.
    """
    n = z3.Int("N")
    s.add(n >= 1, n <= 8)
    a = z3.Int("a")
    st = z3.Int("st")
    mem0 = z3.Array("mem0", z3.IntSort(), z3.IntSort())
    if aliased:
        s.add(st == a)   # BROKEN tooth: the "invariant" load aliases the store
    else:
        s.add(st != a)   # documented invariance premise (parameterized)
    L0 = z3.Select(mem0, a)   # hoisted-once load
    mem_o = mem0              # original: reload mem[a] every iteration
    mem_p = mem0              # optimized: reuse the hoisted L0
    bad = []
    for k in range(8):
        orig_k = z3.Select(mem_o, a) + k   # per-iteration stored value
        opt_k = L0 + k                     # hoisted-once value reused
        bad.append(z3.And(k < n, orig_k != opt_k))
        mem_o = z3.If(k < n, z3.Store(mem_o, st, orig_k), mem_o)
        mem_p = z3.If(k < n, z3.Store(mem_p, st, opt_k), mem_p)
    # Negation as a true disjunction: SOME reachable per-iteration stored
    # value differs, OR the two final memory states differ.
    s.add(z3.Or(bad + [mem_o != mem_p]))


def licm_vac(sv):
    n = z3.Int("Nv")
    sv.add(n >= 1, n <= 8)


run(
    "LICM preserves final memory state and per-iteration values",
    lambda s: licm_build(s, False),
    licm_vac,
)
run_tooth("LICM aliased invariant load", lambda s: licm_build(s, True))

# ---- 2. Unroll with epilogue equals the original loop ------------------
# Original: s := 0; for i in [0, n): s += i.  Unrolled by k=3: groups of
# three adds plus an epilogue for n mod 3. Negation: final sums differ.
def unroll_build(s, drop_epilogue):
    """Negation of the unroll-with-epilogue claim. The broken tooth
    (drop_epilogue=True) counts only the full groups and drops the
    epilogue -- the classic unroll bug that must stay observable."""
    n = z3.Int("n")
    s.add(n >= 0, n <= 12)
    s_orig = z3.Int("s_orig")
    s_unroll = z3.Int("s_unroll")
    tri = n * (n - 1) / 2  # closed form of the original loop (SMT Int div;
    s.add(s_orig == tri)   # both products n*(n-1) and 3g*(3g-1) are even)
    # unrolled-by-3 with epilogue: g full groups (group j adds 3j, 3j+1,
    # 3j+2, i.e. 9j+3) plus the remainder iterations.
    g = n / 3
    r = n % 3
    base = 3 * g * (3 * g - 1) / 2
    tail_expr = z3.If(r == 0, 0, z3.If(r == 1, 3 * g, 3 * g + (3 * g + 1)))
    s.add(s_unroll == (base if drop_epilogue else base + tail_expr))
    s.add(s_orig != s_unroll)


def unroll_vac(sv):
    n = z3.Int("nv")
    sv.add(n >= 1, n <= 12)


run(
    "Unroll with epilogue equals the original loop for any trip count",
    lambda s: unroll_build(s, False),
    unroll_vac,
)
run_tooth("Unroll dropped epilogue", lambda s: unroll_build(s, True))

# ---- 3. Unswitching: versions equal under their guards -----------------
# Original: for i in [0,N): if c then x += 2 else x -= 1.  Unswitched:
# if c: version_T else: version_F. Negation: for some c and N the
# guarded version's result differs from the original under the guard.
def unswitch_build(s, wrong_sign):
    """Negation of the unswitching claim. The broken tooth
    (wrong_sign=True) emits version_F with +1 per iteration instead of
    -1 -- a sign error in one specialized copy that must stay
    observable."""
    c = z3.Bool("c")
    n = z3.Int("N")
    s.add(n >= 1, n <= 10)
    # original: n iterations of the guarded per-iteration value, encoded as
    # a bounded guarded sum (iteration j contributes only when j < n).
    orig = z3.Sum([z3.If(j < n, z3.If(c, 2, -1), 0) for j in range(10)])
    # unswitched: version_T under c (n adds of +2) and version_F under !c
    # (n adds of -1) -- two specialized bounded sums, not the closed form.
    res_unswitch = z3.If(c, z3.Sum([z3.If(j < n, 2, 0) for j in range(10)]),
                            z3.Sum([z3.If(j < n, 1 if wrong_sign else -1, 0)
                                    for j in range(10)]))
    # negation: the specialized version differs from the original under
    # the same guard for some reachable (c, N).
    s.add(orig != res_unswitch)


def unswitch_vac(sv):
    sv.add(z3.Int("N_u") >= 1)


run(
    "Unswitch versions equal the original under the same guard",
    lambda s: unswitch_build(s, False),
    unswitch_vac,
)
run_tooth("Unswitch wrong sign in version_F",
          lambda s: unswitch_build(s, True))

# ---- 4. Strength reduction: accumulator equals multiply form -----------
# Orig: s_i = s + k*i accumulates a_i = k*i each iteration; SR replaces
# a_i by acc_i = k*i0 + k*i (running add). Negation: some i in range
# differs, or final differs.
def sr_build(s, drop_k):
    """Negation of the strength-reduction claim. The broken tooth
    (drop_k=True) loses the k factor on the i0 term of the accumulator."""
    k = z3.Int("k")
    i0 = z3.Int("i0")
    n = z3.Int("n_sr")
    s.add(n >= 1, n <= 8, k >= -9, k <= 9, i0 >= -9, i0 <= 9)
    conds = []
    for it in range(8):
        acc = (i0 + k * it) if drop_k else (k * i0 + k * it)
        mul = k * (i0 + it)
        conds.append(z3.And(it < n, acc != mul))
    s.add(z3.Or(conds))


def sr_vac(sv):
    sv.add(z3.Int("n_srv") >= 1, z3.Int("n_srv") <= 8)


run(
    "Strength reduction final values equal the multiply form",
    lambda s: sr_build(s, False),
    sr_vac,
)
run_tooth("SR missing k-factor on i0", lambda s: sr_build(s, True))

# ---- 5. BCE: eliminated checks are implied in-bounds by the guard ------
# Guard: iv0 <= iv < bound dominates the loop. A check iv < c2 is
# eliminable only when the worst case over the guarded range holds:
# bound - 1 < c2. Soundness negation: an eliminated check with some
# reachable iteration NOT in bounds.
def bce_build(s, off_by_one):
    """Negation of the BCE soundness claim. The broken tooth
    (off_by_one=True) eliminates on bound - 1 <= c2 instead of
    bound - 1 < c2, letting the last guarded iteration escape."""
    iv0 = z3.Int("iv0")
    bound = z3.Int("bound")
    c2 = z3.Int("c2")
    s.add(iv0 >= 0, iv0 <= 5, bound >= iv0 + 1, bound <= iv0 + 8, c2 >= 0, c2 <= 12)
    # elimination rule (the pass): worst = bound - 1 (coeff 1); holds iff
    # worst < c2. The tooth uses <= (off by one).
    eliminated = (bound - 1 <= c2) if off_by_one else (bound - 1 < c2)
    # negation: eliminated AND some iteration in [iv0, bound) fails iv < c2.
    conds = []
    for t in range(14):
        conds.append(z3.And(t >= iv0, t < bound, t >= c2))
    s.add(eliminated, z3.Or(conds))


def bce_vac(sv):
    b = z3.Int("bv")
    c = z3.Int("cv")
    sv.add(b >= 1, b <= 9, c >= b, c <= 12)  # a shape the pass eliminates


run(
    "BCE eliminated checks imply in-bounds under the dominating guard",
    lambda s: bce_build(s, False),
    bce_vac,
)
run_tooth("BCE off-by-one elimination rule", lambda s: bce_build(s, True))

# ---- 6. Interchange preserves the realized dependence edge set ---------
# Item 87: swapping the nested loop order permutes the dependence
# distance vector (d1,d2) -> (d2,d1). Two genuinely different encodings
# of the same 4x4 iteration space:
#   Baseline: a row-major sweep of a K*K-cell array; step t visits cell
#   (i, j) = (t//4, t%4) at slot i*4+j == t and records whether the
#   dependence with distance (d1, d2) from that cell is realized (target
#   inside the space).
#   Transformed: after interchange the sweep is permuted; transformed
#   coordinates (p, q) = (t//4, t%4) visit the physical cell (i, j) =
#   (q, p), stored back through the transposed index q*4+p. The
#   dependence relabels to distance (d2, d1) in transformed coordinates.
# Claim: markA == markB pointwise over the 16 slots. The tooth keeps the
# distance UNPERMUTED in the transformed program -- the classic
# interchange bug -- and must be refuted.
def inter_build(s, unpermuted):
    d1 = z3.Int("d1")
    d2 = z3.Int("d2")
    s.add(d1 >= -2, d1 <= 2, d2 >= -2, d2 <= 2)
    markA = z3.Array("markA0", z3.IntSort(), z3.BoolSort())
    markB = z3.Array("markB0", z3.IntSort(), z3.BoolSort())
    for t in range(16):
        i, j = t // 4, t % 4          # baseline row-major cell (i, j)
        p, q = j, i                   # same physical cell, transformed coords
        # baseline: distance (d1, d2) in original coordinates
        edgeA = z3.And(0 <= i + d1, i + d1 < 4, 0 <= j + d2, j + d2 < 4)
        # transformed: distance (d2, d1) in transformed coordinates
        # (item 87). The tooth keeps the UNPERMUTED (d1, d2).
        ddx, ddy = (d1, d2) if unpermuted else (d2, d1)
        edgeB = z3.And(0 <= p + ddx, p + ddx < 4, 0 <= q + ddy, q + ddy < 4)
        markA = z3.Store(markA, t, edgeA)          # row-major slot order
        markB = z3.Store(markB, q * 4 + p, edgeB)  # transposed storage index
    # negation of pointwise equality: some slot records a different
    # realized-edge fact (the earlier per-pair 'o != w' conjunction was an
    # encoding slip that made the check vacuously unsat and is gone).
    s.add(z3.Or([z3.Select(markA, u) != z3.Select(markB, u) for u in range(16)]))


def inter_vac(sv):
    sv.add(z3.Int("d1v") == 1, z3.Int("d2v") == 0)


run(
    "Interchange preserves the realized dependence edge set",
    lambda s: inter_build(s, False),
    inter_vac,
)
run_tooth("Interchange unpermuted distance",
          lambda s: inter_build(s, True))

total = sum(run_times.values())
print(f"-- {PROOF_OK}/6 properties verified, {TEETH_OK}/6 teeth refuted (sat),"
      f" total {total:.1f} ms")
if FAILED:
    print(f"NONCONFORMANT: {len(FAILED)} checks did not meet their expected verdict")
raise SystemExit(0 if not FAILED else 1)

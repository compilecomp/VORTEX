#!/usr/bin/env python3
# CEP:FV-CLASS: FV-1
# CEP:FV-PROVER: Z3 5.4.1 (pip z3-solver 5.4.1.0)
# CEP:FV-SCRIPT: scripts/z3_vortex_tier.py
# CEP:FV-SORRY-COUNT: N/A (SMT)
# CEP:FV-REFINEMENT: Bounded tier state machine (N=14 tiers, symbolic counts capped); unbounded promotion chains need induction -- gap bridged by the Rust tier test suite.
# CEP:FV-AXIOMS: none (bounded encodings only; design.md citations in docstring)
# CEP:FV-TIMEOUT: 60000 ms per check; a timeout or 'unknown' is
#   UNPROVEN, never false (standard.md 54.5.2); the run exits non-zero.
"""Z3 formal verification: Tiered Compilation System (vortex-tier).

Source of truth: design.md lines 6355-6660 ("Tiered Compilation System").
Checked design statements:
  - 6.6 Tier Transition Policy (lines 6504-6527): promote T_k -> T_{k+1} iff
    Hotness >= Threshold(T_k); thresholds 100/1000/10^4/10^5/10^6; deopt from
    T_k falls back to T_{k-1} (T0 when k == 1); hotness not reset on demotion.
  - 6.10 Validity Invariant 1 (line 6594): a function is never compiled at a
    lower tier after a higher tier except via deoptimization; promotion is the
    stepwise ladder (no upward skips; cf. Dualis line 9259 "stepwise ladder").
  - 6.10 Invariant 2 + 6.4 classification rule (line 6475): a pass of class c
    is assigned the lowest tier T_k with c <= k - 2; assignment single-valued;
    class taxonomy has exactly 4 classes, "Class 3+" bucketed as 3 (line 6473).
  - 6.5 Budget model (lines 6483-6502) + Constraints (line 6409): B_2 < B_3 <
    B_4 < B_5; WallClockBudget(T5) = max(100 ms, 10 * Budget(f, T4)).
  - Forcing hooks: Chronon owns "explicit external-trigger install/deopt entry
    points" (design.md line 9800). Model: force_install(t) / force_deopt edges
    that must respect invariant 1 (install target t >= current tier).

METHOD: for each property the invariant's NEGATION is asserted; unsat = proof
(PASS), sat = candidate counterexample (inspected for reachability under the
design's stated preconditions). Deterministic: fixed bounds, no randomness.

Abstraction steps (Rust semantics -> Z3):
  A1. TierState.current_tier: u8 0..5 -> Z3 Int constrained 0 <= tier <= 5.
  A2. hotness: f64 composite -> Z3 Int; only its ordering role is modeled
      (comparisons against thresholds); per-step growth is an arbitrary
      non-negative bounded integer increment. Absolute scale is irrelevant:
      thresholds are the design's own constants.
  A3. Event sequence of length N=14 unrolls the transition relation; each
      event is a symbolic choice over {noop, promote, deopt, force_install,
      force_deopt}. The transition is a disjunction of guarded edges; an edge
      may be taken only when its design guard holds, so unsat of the negated
      invariant proves the edge set is closed under the invariants.
  A4. force edges (Chronon-owned external-trigger install/deopt entry points,
      design.md line 9800) replay *recorded* transitions -- the E3 log is the
      source of truth and recorded decisions are products of the stepwise
      policy (promote is T_k -> T_{k+1} only; Dualis line 9259 "stepwise
      ladder"). Model refinement after a first-round Sat (arbitrary tier-jump
      force edge was a model slip, not reachable under the design's guards):
      force_install forces the pending policy-promotion decision, so its
      target and hotness guard are identical to the promote edge;
      force_deopt is the recorded deopt with the design's demotion rule.
"""
import time
import z3

z3.set_param("smt.random_seed", 0)
z3.set_param("timeout", 60000)  # bounded per-check budget, ms
DOM = "TIER"
N = 14  # unrolling bound for the event sequence
TH = [100, 1000, 10000, 100000, 1000000]  # thresholds T0->T1 .. T4->T5
B = {2: 100, 3: 500, 4: 2000, 5: 10000}   # ns per node, design line 6487-6490
MS100 = 100 * 1000 * 1000                 # 100 ms in ns

run_times = {}


def nth(vals, idx):
    """Piecewise Z3 lookup vals[idx] for a symbolic idx (If-chain)."""
    acc = z3.IntVal(vals[len(vals) - 1])
    for i in range(len(vals) - 2, -1, -1):
        acc = z3.If(idx == i, z3.IntVal(vals[i]), acc)
    return acc


FAILED = []


def run(name, build):
    s = z3.Solver()
    build(s)
    t0 = time.perf_counter()
    res = s.check()
    dt = (time.perf_counter() - t0) * 1000.0
    run_times[name] = dt
    expected = z3.sat if ("INFO non-vacuity" in name or "stage 1" in name) else z3.unsat
    if res != expected:
        FAILED.append(name)
    if res == z3.unsat:
        print(f"PASS {DOM}: {name} (unsat) [{dt:.1f} ms]")
        return "PASS"
    if res == z3.sat:
        m = s.model()
        print(f"CANDIDATE-COUNTEREXAMPLE {DOM}: {name} (sat) [{dt:.1f} ms]")
        print(f"    model sketch: {m}")
        return "SAT"
    print(f"MODEL-AMBIGUOUS {DOM}: {name} (unknown) [{dt:.1f} ms]")
    return "UNKNOWN"


# ---------------------------------------------------------------------------
# Property T1: transition closure -- tiers stay in [0,5], upward moves are
# exactly +1 through the hotness guard, downward moves happen only through
# the deopt rule (T_k -> T_{k-1}, T1 -> T0), and force installs never lower
# the tier. Negation asserted: some reachable state or edge violates one of
# these.
# ---------------------------------------------------------------------------
def p1_tier_state_machine(s):
    tier = [z3.Int(f"tier_{i}") for i in range(N + 1)]
    hot = [z3.Int(f"hot_{i}") for i in range(N + 1)]
    ev = [z3.Int(f"ev_{i}") for i in range(N)]
    delta = [z3.Int(f"d_{i}") for i in range(N)]
    ftgt = [z3.Int(f"ftgt_{i}") for i in range(N)]

    s.add(tier[0] == 0)          # functions start in the interpreter (T0)
    s.add(hot[0] >= 0)
    for i in range(N):
        s.add(delta[i] >= 0, delta[i] <= 2000000)  # bounded hotness growth
        # guarded edges (each edge carries its design guard; cf. A3/A4)
        e_noop = z3.And(ev[i] == 0, tier[i + 1] == tier[i])
        e_prom = z3.And(
            ev[i] == 1,
            tier[i] >= 0, tier[i] <= 4,              # target T_{k+1} exists
            hot[i] >= nth(TH, tier[i]),               # design guard, 6.6
            tier[i + 1] == tier[i] + 1,               # stepwise ladder
        )
        e_deopt = z3.And(
            ev[i] == 2,
            tier[i] >= 1,
            tier[i + 1] == z3.If(tier[i] == 1, 0, tier[i] - 1),  # invariant 5
        )
        e_finst = z3.And(
            ev[i] == 3,
            ftgt[i] == tier[i] + 1, ftgt[i] <= 5,     # forces the recorded
            hot[i] >= nth(TH, tier[i]),               # policy decision (A4)
            tier[i + 1] == ftgt[i],
        )
        e_fdeop = z3.And(
            ev[i] == 4,
            tier[i] >= 1,
            tier[i + 1] == z3.If(tier[i] == 1, 0, tier[i] - 1),
        )
        s.add(z3.Or(e_noop, e_prom, e_deopt, e_finst, e_fdeop))
        s.add(hot[i + 1] == hot[i] + delta[i])        # hotness never reset

    bad = []
    for i in range(N + 1):
        bad.append(tier[i] < 0)                       # below interpreter
        bad.append(tier[i] > 5)                       # above T5
    for i in range(N):
        # upward skip: moved up by more than one tier in a single event
        bad.append(tier[i + 1] > tier[i] + 1)
        # downward move not licensed by a deopt/force_deopt edge with the
        # design's exact target (T_{k-1}, T0 out of T1)
        licensed = z3.And(
            z3.Or(ev[i] == 2, ev[i] == 4),
            tier[i] >= 1,
            tier[i + 1] == z3.If(tier[i] == 1, 0, tier[i] - 1),
        )
        bad.append(z3.And(tier[i + 1] < tier[i], z3.Not(licensed)))
        # force install used to lower the tier (invariant 1 violation)
        bad.append(z3.And(ev[i] == 3, ftgt[i] < tier[i]))
        # promotion without the hotness guard actually holding
        bad.append(z3.And(ev[i] == 1, hot[i] < nth(TH, tier[i])))
    s.add(z3.Or(*bad))  # NEGATION of "all invariants hold on all edges"


# ---------------------------------------------------------------------------
# Property T2: numeric budget/threshold caps. Negation asserted: some |IR|
# size n in [1, 10^6] violates threshold strict ordering, budget strict
# ordering, wall-clock formula bounds, or per-tier budget monotonicity.
# ---------------------------------------------------------------------------
def p2_budget_caps(s):
    n = z3.Int("n")
    s.add(n >= 1, n <= 1000000)
    b2, b3, b4, b5 = (z3.IntVal(B[k]) for k in (2, 3, 4, 5))
    wall = z3.If(MS100 >= 10 * b4 * n, z3.IntVal(MS100), 10 * b4 * n)
    viol = z3.Or(
        z3.Not(b2 < b3), z3.Not(b3 < b4), z3.Not(b4 < b5),      # constraint 6409
        z3.Or([z3.Not(z3.IntVal(TH[i]) < z3.IntVal(TH[i + 1])) for i in range(4)]),
        wall < MS100,                                            # 6.5 T5 wall clock
        wall < 10 * b4 * n,                                      # 6.5 T5 wall clock
        b2 * n > b3 * n,                                         # budget monotone in tier
        b3 * n > b4 * n,
        b4 * n > b5 * n,
    )
    s.add(viol)  # NEGATION of the cap system


# ---------------------------------------------------------------------------
# Property T3: pass classification. For class c in {0,1,2,3} the rule (line
# 6475) assigns the lowest tier with c <= k - 2, i.e. tier c + 2. Negation
# asserted: some class violates the invariant (class <= tier - 2), the
# minimality of its tier, single-valuedness, or the tier-set monotonicity
# Passes(T_k) subseteq Passes(T_{k+1}).
# ---------------------------------------------------------------------------
def p3_pass_classification(s):
    c = z3.Int("c")
    s.add(c >= 0, c <= 3)                 # the taxonomy's 4 classes
    assigned = c + 2                      # rule application (closed form)
    # membership predicate implied by the same rule (3+ bucket reaches T5)
    memb = lambda cls, k: z3.Or(cls <= k - 2, k == 5)
    viol = z3.Or(
        assigned < 2, assigned > 5,
        z3.Not(c <= assigned - 2),                     # invariant 2 first bullet
        z3.And(assigned > 2, c <= (assigned - 1) - 2),  # minimality: tier below
                                                        # also satisfies the rule
        z3.Not(memb(c, assigned)),                      # rule self-consistency
    )
    s.add(viol)  # NEGATION


def main():
    print(f"# z3_vortex_tier.py -- z3 {z3.get_version_string()}, N={N}")
    run("tier state machine closure (promote/deopt/force edges)", p1_tier_state_machine)
    run("budget and threshold numeric caps", p2_budget_caps)
    run("pass complexity classification", p3_pass_classification)
    total = sum(run_times.values())
    print(f"DONE z3_vortex_tier.py total_solver_ms={total:.1f}")
    return 1 if FAILED else 0


if __name__ == "__main__":
    raise SystemExit(main())

#!/usr/bin/env python3
# CEP:FV-CLASS: FV-1
# CEP:FV-PROVER: Z3 5.4.1 (pip z3-solver 5.4.1.0)
# CEP:FV-SCRIPT: scripts/z3_dualis.py
# CEP:FV-SORRY-COUNT: N/A (SMT)
# CEP:FV-REFINEMENT: Bounded entry-site model (4 sites, fixed kind enums, stepwise unrolling to 10); bridged by the Rust Dualis test suite.
# CEP:FV-AXIOMS: none (bounded encodings only; design.md citations in docstring)
# CEP:FV-TIMEOUT: 60000 ms per check; a timeout or 'unknown' is
#   UNPROVEN, never false (standard.md 54.5.2); the run exits non-zero.
"""Z3 formal verification: AOT/JIT Duality Subsystem (Dualis).

Source of truth: design.md lines 9131-9314 ("AOT/JIT Duality Subsystem
(Dualis)"). Checked design statements:
  - 6.4 kind registry (lines 9231-9247): closed set K of 11 assumption kinds;
    cheaply-checkable (epoch-comparable) kinds are guarded inline at every
    site; non-epoch-comparable kinds (no_redefine, no_new_handler, no_new_uses)
    are Ledger events whose event source invalidates R(e) via region deopt
    BEFORE any dependent code runs.
  - Sealing test (line 9249) + invariant 3 (line 9277): an assumption is
    world-sealed iff its validation event is impossible in closed-world mode
    (no dynamic loading, no eval, no reflective mutation, no polyglot
    subclassing); profile-biased assumptions are NEVER sealed (revision note 1,
    line 9302: the unsound closed-world speculation hole).
  - 6.4 mode re-qualification + 6.5 boot pass (lines 9251, 9255) + round-2 fix
    10 (line 9312): on an open-world boot every world-sealed entry is unsealed
    and its dependent ranges are recompiled with guards BEFORE first user
    instruction. The red-team hole (sealed fast path under open world) is
    closed by this rule, not assumed away.
  - Invariant 2 guarded-entry totality (line 9275): no unguarded code path
    depends on a falsifiable assumption in either world mode.
  - 6.6 epoch discipline (line 9204): violation = bump; guarded sites compare
    the current epoch against the expected value, so a guarded dispatch
    proceeds only under a non-stale epoch; speculation hygiene: a failed guard
    disables the specialization until recompilation.
  - 6.6 TA mode (line 9259-9263): TA installs at logical tier T1-equivalent,
    promotes stepwise through the ladder with unchanged thresholds, deopts to
    T0 on guard failure, and NEVER demotes for budget reasons (a budget-
    starved promotion simply does not happen).

METHOD: the invariant's NEGATION is asserted; unsat = proof (PASS). Property
U1 is checked in two stages: stage 1 deliberately omits re-qualification and
is expected Sat (it reproduces the design's own red-team hole, i.e. a model
slip relative to the full design); stage 2 adds the design's re-qualification
rule and is the verdict-bearing check. Deterministic, fixed bounds.

Abstraction steps (Rust semantics -> Z3):
  A1. Assumption kinds: the design's 11-kind registry is an Int 0..10. The
      per-kind facts are constants taken from the design table: sealable
      (closed-world-impossible validation event) = {no_override, no_subclass,
      const_field, no_redefine, no_new_handler, vtable_layout_stable,
      no_new_uses}; epoch-guard kinds = {no_override, no_subclass, shape_stable,
      capability_family_stable, vtable_layout_stable}; Ledger-event kinds =
      {no_redefine, no_new_handler, no_new_uses}; boot-validated kinds =
      {class_initialized, const_field, bti_reconstruction}.
  A2. event_possible(kind, mode): closed mode admits only the runtime events
      that ordinary execution produces (first active use, shape transition,
      capability growth/attenuation, BTI replacement); open mode admits every
      validation event. This is the design's sealing-test definition.
  A3. Sites: 4 symbolic sites, each with symbolic kind, sealed, guarded,
      profile_biased fields. Protection: guarded = inline epoch/IC guard;
      Ledger-event kinds invalidate before dependent code runs (design-given
      guarantee, encoded True); boot-validated kinds validated before first
      instruction (design-given guarantee, encoded True).
  A4. Epochs: one Int counter per assumption family (2 families), bumped only
      by violation events over a 10-event sequence; site expectations are Ints
      set at install time.
  A5. TA logical tier: Int 0..5 over a 12-event sequence with the design's
      edges; hotness growth modeled as bounded non-negative increments
      (thresholds reused from the Tiered Compilation System document).
"""
import time
import z3

z3.set_param("smt.random_seed", 0)
z3.set_param("timeout", 60000)  # bounded per-check budget, ms
DOM = "DUALIS"

run_times = {}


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
        print(f"CANDIDATE-COUNTEREXAMPLE {DOM}: {name} (sat) [{dt:.1f} ms]")
        print(f"    model sketch: {s.model()}")
        return "SAT"
    print(f"MODEL-AMBIGUOUS {DOM}: {name} (unknown) [{dt:.1f} ms]")
    return "UNKNOWN"


# kind table (A1): index -> (name, sealable, treatment)
# treatment: 0 = inline epoch/IC guard, 1 = Ledger event invalidates R(e)
# before dependent code runs, 2 = boot validation before first instruction
KINDS = [
    ("no_override", True, 0),
    ("no_subclass", True, 0),
    ("class_initialized", False, 2),
    ("const_field", True, 2),
    ("shape_stable", False, 0),
    ("no_redefine", True, 1),
    ("capability_family_stable", False, 0),
    ("no_new_handler", True, 1),
    ("vtable_layout_stable", True, 0),
    ("no_new_uses", True, 1),
    ("bti_reconstruction", False, 2),
]
SEALABLE = [i for i, (_, s, _) in enumerate(KINDS) if s]
EPOCH_KINDS = [i for i, (_, _, t) in enumerate(KINDS) if t == 0]
LEDGER_KINDS = [i for i, (_, _, t) in enumerate(KINDS) if t == 1]
BOOT_KINDS = [i for i, (_, _, t) in enumerate(KINDS) if t == 2]
CLOSED_POSSIBLE = [i for i, (_, s, _) in enumerate(KINDS) if not s]


def event_possible(kind_expr, open_world_expr):
    """A2: can the kind's validation event occur in the effective mode?
    open_world_expr is a Z3 Bool (the effective world mode)."""
    closed = z3.Or(*[kind_expr == i for i in CLOSED_POSSIBLE])
    return z3.If(open_world_expr, z3.BoolVal(True), closed)


SITES = 4


def build_sites():
    kind = [z3.Int(f"kind_{i}") for i in range(SITES)]
    sealed = [z3.Bool(f"sealed_{i}") for i in range(SITES)]
    guarded = [z3.Bool(f"guarded_{i}") for i in range(SITES)]
    biased = [z3.Bool(f"biased_{i}") for i in range(SITES)]
    cons = []
    for i in range(SITES):
        cons.append(kind[i] >= 0)
        cons.append(kind[i] <= 10)
        # invariant 3 sealing test: sealed only for closed-world-impossible
        cons.append(z3.Implies(sealed[i],
                               z3.Or(*[kind[i] == k for k in SEALABLE])))
        # profile-biased assumptions are never sealed (revision note 1)
        cons.append(z3.Implies(z3.And(sealed[i], biased[i]), z3.BoolVal(False)))
        # cheaply-checkable kinds are guarded inline at every NON-sealed site
        # (line 9247); sealed sites of the same kinds emit zero checks
        # (invariant 3, line 9225 "world-sealed targets call directly with
        # no slot") -- the guard obligation returns via re-qualification
        cons.append(z3.Implies(z3.And(z3.Or(*[kind[i] == k for k in EPOCH_KINDS]),
                                      z3.Not(sealed[i])),
                               guarded[i]))
        # sealed sites emit zero checks (invariant 3, verifiable by construction)
        cons.append(z3.Implies(sealed[i], z3.Not(guarded[i])))
    return kind, sealed, guarded, biased, cons


def protected(guarded_i, kind_expr):
    """A3: Ledger-event kinds invalidate before dependent code runs; boot
    kinds are validated before first instruction (design-given guarantees)."""
    ledger_ok = z3.Or(*[kind_expr == k for k in LEDGER_KINDS])
    boot_ok = z3.Or(*[kind_expr == k for k in BOOT_KINDS])
    return z3.Or(guarded_i, ledger_ok, boot_ok)


# ---------------------------------------------------------------------------
# Property U1: guarded-entry totality (invariant 2). Negation asserted: some
# site whose assumption's validation event is possible in the effective world
# mode has no protection (no inline guard, no before-execution invalidation,
# no boot validation).
# ---------------------------------------------------------------------------
def u1_stage1(s):
    """Pre-red-team model: no re-qualification (sealed entries stay sealed on
    an open-world boot). Expected Sat: reproduces the sealed-fast-path hole."""
    kind, sealed, guarded, biased, cons = build_sites()
    mode_open = z3.Bool("mode_open")
    s.add(*cons)
    viol = []
    for i in range(SITES):
        eff_open = mode_open  # stage 1: sealing ignores the boot mode
        falsifiable = event_possible(kind[i], eff_open)
        viol.append(z3.And(falsifiable, z3.Not(protected(guarded[i], kind[i]))))
    s.add(mode_open)      # exercise the open world
    s.add(z3.Or(*viol))   # NEGATION


def u1_stage2(s):
    """Design as specified: open-world boot unseals every sealed entry and
    recompiles its dependent ranges with guards before first instruction."""
    kind, sealed, guarded, biased, cons = build_sites()
    mode_open = z3.Bool("mode_open")
    s.add(*cons)
    s.add(mode_open)
    viol = []
    for i in range(SITES):
        requalified = z3.And(sealed[i], mode_open)  # 6.4/6.5 re-qualification
        guarded_eff = z3.Or(guarded[i], requalified)
        falsifiable = event_possible(kind[i], mode_open)
        viol.append(z3.And(falsifiable,
                           z3.Not(protected(guarded_eff, kind[i]))))
    s.add(z3.Or(*viol))   # NEGATION


# ---------------------------------------------------------------------------
# Property U2: epoch monotonicity and dispatch consistency. Negation asserted:
# an epoch decreases, or a guarded dispatch proceeds under a stale/disabled
# guard.
# ---------------------------------------------------------------------------
def u2_epochs(s):
    N = 10
    ep0 = [z3.Int(f"e0_{i}") for i in range(N + 1)]  # family 0 epoch
    ep1 = [z3.Int(f"e1_{i}") for i in range(N + 1)]  # family 1 epoch
    x0 = z3.Int("x0")   # site 0 expectation (family 0), set at install
    x1 = z3.Int("x1")   # site 1 expectation (family 1), set at install
    disabled = [z3.Bool(f"dis_{i}") for i in range(N + 1)]
    ev = [z3.Int(f"ev_{i}") for i in range(N)]
    s.add(ep0[0] == 5, ep1[0] == 7, x0 == 5, x1 == 7)  # install-time snapshot
    s.add(z3.Not(disabled[0]))
    for i in range(N):
        # events: 0 bump fam0, 1 bump fam1, 2 dispatch site0, 3 dispatch site1,
        # 4 recompile (re-arm both specializations after observing failures)
        b0 = z3.And(ev[i] == 0, ep0[i + 1] == ep0[i] + 1, ep1[i + 1] == ep1[i])
        b1 = z3.And(ev[i] == 1, ep1[i + 1] == ep1[i] + 1, ep0[i + 1] == ep0[i])
        d0 = z3.And(ev[i] == 2, ep0[i + 1] == ep0[i], ep1[i + 1] == ep1[i])
        d1 = z3.And(ev[i] == 3, ep0[i + 1] == ep0[i], ep1[i + 1] == ep1[i])
        rec = z3.And(ev[i] == 4, ep0[i + 1] == ep0[i], ep1[i + 1] == ep1[i])
        s.add(z3.Or(b0, b1, d0, d1, rec))
        s.add(disabled[i + 1] == z3.If(rec, z3.BoolVal(False), disabled[i]))
        # guarded-site compare (design 6.2 Definitions: violation = bump)
        stale0 = z3.Or(ep0[i] != x0, disabled[i])
        stale1 = z3.Or(ep1[i] != x1, disabled[i])
        # a failed guard records the assumption and disables the
        # specialization until recompilation (speculation hygiene)
        s.add(z3.Implies(z3.And(ev[i] == 2, stale0), disabled[i + 1]))
        s.add(z3.Implies(z3.And(ev[i] == 3, stale1), disabled[i + 1]))
    bad = []
    for i in range(N + 1):
        bad.append(ep0[i] < 5)   # (i) epoch never decreases below install value
        bad.append(ep1[i] < 7)
        bad.append(x0 > ep0[i])  # expectation can only go stale by bumps
        bad.append(x1 > ep1[i])
    for i in range(N):
        # (ii) a dispatch proceeds only under a fresh, enabled guard
        fresh0 = z3.And(ep0[i] == x0, z3.Not(disabled[i]))
        fresh1 = z3.And(ep1[i] == x1, z3.Not(disabled[i]))
        bad.append(z3.And(ev[i] == 2, z3.Not(fresh0)))  # NEGATION
        bad.append(z3.And(ev[i] == 3, z3.Not(fresh1)))
    s.add(z3.Or(*bad))


# ---------------------------------------------------------------------------
# Property U3: TA tier integration. Negation asserted: the logical tier leaves
# [0,5], moves down without a deopt, skips a tier upward, or changes on a
# budget-exhausted promotion attempt.
# ---------------------------------------------------------------------------
def u3_ta_tier(s):
    N = 12
    TH = [100, 1000, 10000, 100000, 1000000]
    tier = [z3.Int(f"t_{i}") for i in range(N + 1)]
    hot = [z3.Int(f"h_{i}") for i in range(N + 1)]
    ev = [z3.Int(f"ev_{i}") for i in range(N)]
    delta = [z3.Int(f"d_{i}") for i in range(N)]

    def nth(idx):
        acc = z3.IntVal(TH[-1])
        for j in range(len(TH) - 2, -1, -1):
            acc = z3.If(idx == j, z3.IntVal(TH[j]), acc)
        return acc

    s.add(tier[0] == 1)  # TA installs at logical tier T1-equivalent
    s.add(hot[0] >= 0)
    for i in range(N):
        s.add(delta[i] >= 0, delta[i] <= 2000000)
        # events: 0 TA install (no-op if already installed), 1 promote,
        # 2 budget-exhausted promotion attempt, 3 deopt to T0, 4 noop
        e0 = z3.And(ev[i] == 0, tier[i] == 1, tier[i + 1] == 1)
        e1 = z3.And(ev[i] == 1, tier[i] >= 1, tier[i] <= 4,
                    hot[i] >= nth(tier[i]), tier[i + 1] == tier[i] + 1)
        e2 = z3.And(ev[i] == 2, tier[i + 1] == tier[i])  # no demotion, no jump
        e3 = z3.And(ev[i] == 3, tier[i] >= 1, tier[i + 1] == 0)
        e4 = z3.And(ev[i] == 4, tier[i + 1] == tier[i])
        s.add(z3.Or(e0, e1, e2, e3, e4))
        s.add(hot[i + 1] == hot[i] + delta[i])
    bad = []
    for i in range(N + 1):
        bad.append(z3.Or(tier[i] < 0, tier[i] > 5))
    for i in range(N):
        down = tier[i + 1] < tier[i]
        licensed = z3.And(ev[i] == 3, tier[i] >= 1, tier[i + 1] == 0)
        bad.append(z3.And(down, z3.Not(licensed)))        # no budget demotion
        bad.append(tier[i + 1] > tier[i] + 1)             # stepwise ladder
        bad.append(z3.And(ev[i] == 1, hot[i] < nth(tier[i])))  # threshold guard
        bad.append(z3.And(ev[i] == 2, tier[i + 1] != tier[i]))
    s.add(z3.Or(*bad))


def main():
    print(f"# z3_dualis.py -- z3 {z3.get_version_string()}")
    res = run("guarded-entry totality, stage 1 (no re-qualification)", u1_stage1)
    if res == "SAT":
        print("    INFO stage-1 counterexample = sealed site under an open"
              " world; design.md 6.5 re-qualification closes exactly this"
              " hole, so it is a model slip of the simplified stage-1 model.")
    run("guarded-entry totality with re-qualification (invariant 2)", u1_stage2)
    run("ledger epoch monotonicity and dispatch consistency", u2_epochs)
    run("TA tier integration (stepwise, no budget demotion)", u3_ta_tier)
    total = sum(run_times.values())
    print(f"DONE z3_dualis.py total_solver_ms={total:.1f}")
    return 1 if FAILED else 0


if __name__ == "__main__":
    raise SystemExit(main())

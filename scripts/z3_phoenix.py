#!/usr/bin/env python3
# CEP:FV-CLASS: FV-1
# CEP:FV-PROVER: Z3 5.4.1 (pip z3-solver 5.4.1.0)
# CEP:FV-SCRIPT: scripts/z3_phoenix.py
# CEP:FV-SORRY-COUNT: N/A (SMT)
# CEP:FV-REFINEMENT: Bounded frame/class model; bridged by the Rust Phoenix test suite.
# CEP:FV-AXIOMS: none (bounded encodings only; design.md citations in docstring)
# CEP:FV-TIMEOUT: 60000 ms per check; a timeout or 'unknown' is
#   UNPROVEN, never false (standard.md 54.5.2); the run exits non-zero.
"""Z3 formal verification: Live Hot Code Swapping Subsystem (Phoenix).

Source of truth: design.md lines 10032-10213 ("Live Hot Code Swapping
Subsystem (Phoenix)"). Checked design statements:
  - Invariant 1 migration totality (line 10174) + 6.4 (line 10141): every
    old-frame state has a continuation -- certified-mapped, uncertified-T0,
    or structural-T0; no fourth outcome; M's totality is by construction.
  - Invariant 5 no-monitor-migration (line 10182) + 6.6 effect barriers
    (line 10158): a frame with a non-empty held-monitor set defers until the
    set empties; monitor ownership never transfers across a migration.
  - Invariant 4 publish atomicity + 6.8 overlapping swaps (line 10168):
    swaps of one function are serialized with drain: swap B begins only
    after swap A's residency reaches zero or B's maps are explicitly chained.
  - 6.8 residency and reclamation (line 10170) + constraint (line 10093):
    after publication new calls dispatch to R_new, so residency of R_old is
    non-increasing; reclamation is residency-gated (reclaim only at zero);
    DICE version pruning is overridden by residency: versions referenced by
    live migration maps are pinned until residency zero.

METHOD: the invariant's NEGATION is asserted; unsat = proof (PASS).
Deterministic, fixed bounds, no randomness.

Abstraction steps (Rust semantics -> Z3):
  A1. Migration decision: anchor class in {certified, structural-match-without-
      certificate, structural-change}; the decision function is the design's
      case split; held_monitors is a bounded Int; a frame's outcome is
      {mapped, t0, defer}. Uncertified/structural anchors always have the T0
      materialization fallback, which is what makes totality provable.
  A2. Residency: one Int aggregating frames executing R_old, return addresses
      into R_old held by any region, and FFI resume slots targeting R_old
      (design line 10109); post-publication events only release or hold it.
  A3. Swap serialization: two swap instances with active flags, residency
      counter and a chained flag over 8 symbolic events.
"""
import time
import z3

z3.set_param("smt.random_seed", 0)
z3.set_param("timeout", 60000)  # bounded per-check budget, ms
DOM = "PHOENIX"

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


# ---------------------------------------------------------------------------
# Property P1: migration decision totality and no-monitor-migration
# (invariants 1 and 5). Negation asserted: some (anchor class, held-monitors)
# combination has no outcome, an uncertified anchor is mapped, or a frame
# holding a monitor is migrated.
# ---------------------------------------------------------------------------
def p1_migration_totality(s):
    cls = [z3.Int(f"cls_{k}") for k in range(3)]
    held = [z3.Int(f"held_{k}") for k in range(3)]
    out = [z3.Int(f"out_{k}") for k in range(3)]  # 0 mapped, 1 t0, 2 defer
    bad = []
    for k in range(3):
        s.add(cls[k] == k)
        s.add(held[k] >= 0)
        # design decision function (6.4): certified -> mapped (single-frame
        # re-entry); structural match without certificate -> T0; structural
        # change -> T0; monitor-holding frames defer instead (6.6)
        mapped = z3.And(cls[k] == 0, held[k] == 0)
        deferred = held[k] > 0
        s.add(out[k] == z3.If(mapped, 0, z3.If(deferred, 2, 1)))
        bad.append(z3.Or(out[k] < 0, out[k] > 2))          # no fourth outcome
        bad.append(z3.And(out[k] == 0, cls[k] != 0))       # uncertified mapped
        bad.append(z3.And(out[k] == 0, held[k] > 0))       # monitor migrated
        bad.append(z3.And(out[k] == 2, held[k] == 0))      # defer without monitor
    s.add(z3.Or(*bad))  # NEGATION


def p1_nonvac(s):
    """Non-vacuity: a certified, monitor-free frame can be mapped."""
    cls = z3.Int("cls")
    held = z3.Int("held")
    out = z3.Int("out")
    s.add(cls == 0, held == 0)
    s.add(out == z3.If(z3.And(cls == 0, held == 0), 0,
                       z3.If(held > 0, 2, 1)))
    s.add(out == 0)


# ---------------------------------------------------------------------------
# Property P2: residency monotonicity, reclaim gating, DICE pin override
# (6.8). Negation asserted: residency increases after publication, code is
# reclaimed at nonzero residency or twice, or a live-map version is pruned
# before residency zero.
# ---------------------------------------------------------------------------
def p2_residency(s):
    N = 10
    res = [z3.Int(f"res_{i}") for i in range(N + 1)]
    reclaimed = [z3.Bool(f"rc_{i}") for i in range(N + 1)]
    map_live = [z3.Bool(f"ml_{i}") for i in range(N + 1)]
    ev = [z3.Int(f"ev_{i}") for i in range(N)]
    # 0 frame exits R_old, 1 return address released, 2 FFI slot released,
    # 3 new call (dispatches to R_new: no residency change), 4 reclaim,
    # 5 DICE prune at quiescence
    s.add(res[0] == 3, z3.Not(reclaimed[0]), map_live[0])
    for i in range(N):
        dec = z3.And(res[i] >= 1, res[i + 1] == res[i] - 1)
        hold = res[i + 1] == res[i]
        e0 = z3.And(ev[i] == 0, dec, map_live[i + 1] == map_live[i],
                    reclaimed[i + 1] == reclaimed[i])
        e1 = z3.And(ev[i] == 1, dec, map_live[i + 1] == map_live[i],
                    reclaimed[i + 1] == reclaimed[i])
        e2 = z3.And(ev[i] == 2, dec, map_live[i + 1] == map_live[i],
                    reclaimed[i + 1] == reclaimed[i])
        e3 = z3.And(ev[i] == 3, hold, map_live[i + 1] == map_live[i],
                    reclaimed[i + 1] == reclaimed[i])
        e4 = z3.And(ev[i] == 4, z3.Not(reclaimed[i]), res[i] == 0,
                    reclaimed[i + 1], hold,
                    map_live[i + 1] == z3.BoolVal(False),
                    map_live[i] == z3.BoolVal(False))
        # DICE pruning guard: versions referenced by live migration maps are
        # pinned until residency zero (design constraint, line 10093)
        e5 = z3.And(ev[i] == 5, z3.Implies(map_live[i], res[i] == 0),
                    map_live[i + 1] == z3.BoolVal(False), hold,
                    reclaimed[i + 1] == reclaimed[i])
        s.add(z3.Or(e0, e1, e2, e3, e4, e5))
    bad = []
    for i in range(N):
        bad.append(res[i + 1] > res[i])                  # residency increase
        bad.append(z3.And(ev[i] == 4,
                          z3.Not(z3.And(res[i] == 0,
                                        z3.Not(reclaimed[i])))))  # reclaim guard
        bad.append(z3.And(ev[i] == 5, map_live[i], res[i] > 0))   # pin override
    for i in range(N + 1):
        bad.append(res[i] < 0)
        bad.append(z3.And(reclaimed[i], res[i] > 0))     # reclaim w/ residency
    s.add(z3.Or(*bad))  # NEGATION


# ---------------------------------------------------------------------------
# Property P3: swap serialization with drain (6.8). Negation asserted: two
# unchained swaps of one function overlap.
# ---------------------------------------------------------------------------
def p3_swap_serialization(s):
    N = 8
    a_act = [z3.Bool(f"a_{i}") for i in range(N + 1)]
    b_act = [z3.Bool(f"b_{i}") for i in range(N + 1)]
    a_res = [z3.Int(f"ar_{i}") for i in range(N + 1)]
    chained = z3.Bool("chained")
    ev = [z3.Int(f"ev_{i}") for i in range(N)]  # 0 begin A, 1 begin B,
                                                # 2 A frame exit, 3 complete A,
                                                # 4 complete B, 5 noop
    s.add(z3.Not(a_act[0]), z3.Not(b_act[0]), a_res[0] == 2)
    for i in range(N):
        # begin A requires drain too: B inactive, or maps chained (6.8
        # serialization is symmetric over swaps of one function)
        e0 = z3.And(ev[i] == 0, z3.Or(z3.Not(b_act[i]), chained),
                    z3.Not(a_act[i]), a_act[i + 1],
                    b_act[i + 1] == b_act[i], a_res[i + 1] == a_res[i])
        # begin B requires drain: A inactive, or residency zero, or chained
        e1 = z3.And(ev[i] == 1,
                    z3.Or(z3.Not(a_act[i]), a_res[i] == 0, chained),
                    b_act[i + 1], a_act[i + 1] == a_act[i],
                    a_res[i + 1] == a_res[i])
        e2 = z3.And(ev[i] == 2, a_res[i] >= 1, a_res[i + 1] == a_res[i] - 1,
                    a_act[i + 1] == a_act[i], b_act[i + 1] == b_act[i])
        e3 = z3.And(ev[i] == 3, z3.Not(a_act[i + 1]), a_act[i],
                    b_act[i + 1] == b_act[i], a_res[i + 1] == a_res[i])
        e4 = z3.And(ev[i] == 4, b_act[i], z3.Not(b_act[i + 1]),
                    a_act[i + 1] == a_act[i], a_res[i + 1] == a_res[i])
        e5 = z3.And(ev[i] == 5, a_act[i + 1] == a_act[i],
                    b_act[i + 1] == b_act[i], a_res[i + 1] == a_res[i])
        s.add(z3.Or(e0, e1, e2, e3, e4, e5))
    bad = []
    for i in range(N + 1):
        # overlap is a violation only while A still has residency: beginning
        # B after A's residency reaches zero is the design's drain condition
        bad.append(z3.And(a_act[i], b_act[i], a_res[i] > 0, z3.Not(chained)))
        bad.append(a_res[i] < 0)
    s.add(z3.Or(*bad))  # NEGATION


def main():
    print(f"# z3_phoenix.py -- z3 {z3.get_version_string()}")
    run("migration decision totality + no-monitor-migration (inv 1, 5)",
        p1_migration_totality, )
    run("INFO non-vacuity: certified monitor-free frame maps", p1_nonvac)
    run("residency monotonicity + reclaim gating + DICE pin (6.8)", p2_residency)
    run("swap serialization with drain (6.8)", p3_swap_serialization)
    total = sum(run_times.values())
    print(f"DONE z3_phoenix.py total_solver_ms={total:.1f}")
    return 1 if FAILED else 0


if __name__ == "__main__":
    raise SystemExit(main())

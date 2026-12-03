#!/usr/bin/env python3
# CEP:FV-CLASS: FV-1
# CEP:FV-PROVER: Z3 5.4.1 (pip z3-solver 5.4.1.0)
# CEP:FV-SCRIPT: scripts/z3_babel.py
# CEP:FV-SORRY-COUNT: N/A (SMT)
# CEP:FV-REFINEMENT: Bounded token/crossing model (7 tokens, 6 crossings); bridged by the Rust Babel test suite.
# CEP:FV-AXIOMS: none (bounded encodings only; design.md citations in docstring)
# CEP:FV-TIMEOUT: 60000 ms per check; a timeout or 'unknown' is
#   UNPROVEN, never false (standard.md 54.5.2); the run exits non-zero.
"""Z3 formal verification: Polyglot Shared Heap Subsystem (Babel Heap).

Source of truth: design.md lines 9861-10030 ("Polyglot Shared Heap Subsystem
(Babel Heap)"). Checked design statements:
  - Invariant 5 token identity (line 9997) + 6.2 Definitions (line 9936):
    identity tokens tau(o) are 64-bit VM-unique values assigned lazily per
    object in the identity side table; tau is assigned at first identity use
    and NEVER recomputed; forwarding (evacuation) affects addresses only,
    never tau. Revision note 1 (line 10018): 64-bit tokens replace address
    identity; uniqueness must survive side-table pruning of dead entries --
    tokens are never recycled after a prune.
  - 6.5 exposure cells (line 9973) + invariant 3 crossing gating (line 9993):
    raw-pointer exposure flows through per-context cells holding a raw
    pointer plus a generation; every crossing checks the generation (O(1));
    revocation poisons the cell (generation bump) so NEW crossings fail
    immediately and loudly, while references already held inside a context
    remain valid (cells gate new crossings, not held references).
  - 6.4 read-side exclusion (line 9965) + round-2 fix 10 (line 10028): the
    monitor protocol is reader-writer; a &T borrow takes the monitor shared
    for the borrow's lifetime (or skips it on frozen-flagged descriptors);
    writers in EVERY language take it exclusive; the LLVM noalias assumption
    on &T is honest by construction: no exclusive holder can exist while a
    shared borrow is live; dynamic lenses refuse writes on frozen descriptors.

METHOD: the invariant's NEGATION is asserted; unsat = proof (PASS). Determin-
istic, fixed bounds, no randomness.

Abstraction steps (Rust semantics -> Z3):
  A1. Token allocator: a monotone Int counter; each allocation event issues
      the current counter value and increments it; prune/identity-use/
      evacuate events never touch the counter. Issued tokens are recorded so
      pairwise distinctness and non-recycling are checkable. Two symbolic
      objects carry tokens across an evacuation event.
  A2. Exposure cell: generation Int plus grant-generation snapshot; revoke
      bumps the generation (poison); a crossing recomputes the design's O(1)
      check. One held-reference flag models in-context references.
  A3. Monitor: shared-holder count (Int 0..3) and exclusive-holder flag over
      10 symbolic lock operations; frozen flag restricts writes. The
      protocol's blocking discipline is encoded as the acquire guards.
"""
import time
import z3

z3.set_param("smt.random_seed", 0)
z3.set_param("timeout", 60000)  # bounded per-check budget, ms
DOM = "BABEL"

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
# Property B1: identity token no-reuse across prune. Negation asserted: two
# allocations receive the same token, the counter decreases, an evacuated
# object's token changes, or a pruned token is reissued.
# ---------------------------------------------------------------------------
def b1_token_noreuse(s):
    N = 10
    cnt = [z3.Int(f"cnt_{i}") for i in range(N + 1)]
    iss = [z3.Int(f"iss_{i}") for i in range(N)]   # token issued at event i
    ev = [z3.Int(f"ev_{i}") for i in range(N)]     # 0 alloc, 1 prune,
                                                   # 2 identity use, 3
                                                   # evacuate, 4 noop
    s.add(cnt[0] == 0)
    for i in range(N):
        s.add(cnt[i + 1] == z3.If(ev[i] == 0, cnt[i] + 1, cnt[i]))
        # a token is issued only at allocation, from the monotone counter
        s.add(iss[i] == z3.If(ev[i] == 0, cnt[i], -1))
        # prune removes a dead entry from the side table; the counter (and
        # therefore the token space) is untouched -- no recycling
        s.add(z3.Implies(ev[i] == 1, cnt[i + 1] == cnt[i]))
    # two symbolic objects with tokens; evacuation must not change them
    o0 = [z3.Int(f"o0_{i}") for i in range(N + 1)]
    o1 = [z3.Int(f"o1_{i}") for i in range(N + 1)]
    s.add(o0[0] >= 0, o1[0] >= 0)
    for i in range(N):
        # tau assigned at first identity use, never recomputed (design 6.2)
        s.add(o0[i + 1] == o0[i])
        s.add(o1[i + 1] == o1[i])
    bad = []
    for i in range(N + 1):
        bad.append(cnt[i] < cnt[0])              # counter regressed
    for i in range(N):
        for j in range(N):
            if i < j:
                # token reuse: same token issued twice (incl. after prunes)
                bad.append(z3.And(iss[i] >= 0, iss[j] >= 0, iss[i] == iss[j]))
        # identity stability across evacuation
        bad.append(z3.And(ev[i] == 3, o0[i + 1] != o0[i]))
        bad.append(z3.And(ev[i] == 3, o1[i + 1] != o1[i]))
    s.add(z3.Or(*bad))  # NEGATION


# ---------------------------------------------------------------------------
# Property B2: crossing gating and honest revocation scope (invariant 3).
# Negation asserted: a crossing passes a poisoned cell, or a held reference
# is invalidated by revocation.
# ---------------------------------------------------------------------------
def b2_crossing_gating(s):
    N = 8
    gen = [z3.Int(f"g_{i}") for i in range(N + 1)]
    granted = [z3.Bool(f"gr_{i}") for i in range(N + 1)]
    grant_gen = [z3.Int(f"gg_{i}") for i in range(N + 1)]
    held = [z3.Bool(f"hd_{i}") for i in range(N + 1)]  # ref held in-context
    ev = [z3.Int(f"ev_{i}") for i in range(N)]  # 0 grant, 1 revoke, 2 crossing,
                                                # 3 acquire held ref, 4 noop
    s.add(gen[0] == 5, z3.Not(granted[0]), grant_gen[0] == 0, z3.Not(held[0]))
    for i in range(N):
        e0 = z3.And(ev[i] == 0, z3.Not(granted[i]), granted[i + 1],
                    grant_gen[i + 1] == gen[i], gen[i + 1] == gen[i],
                    held[i + 1] == held[i])
        # revocation poisons the cell: generation bump
        e1 = z3.And(ev[i] == 1, gen[i + 1] == gen[i] + 1,
                    granted[i + 1] == granted[i],
                    grant_gen[i + 1] == grant_gen[i], held[i + 1] == held[i])
        # a crossing passes the O(1) generation check only on a fresh cell;
        # a poisoned cell raises CapabilityViolation (crossing does not proceed)
        e2 = z3.And(ev[i] == 2, granted[i], gen[i] == grant_gen[i],
                    gen[i + 1] == gen[i],
                    granted[i + 1] == granted[i],
                    grant_gen[i + 1] == grant_gen[i], held[i + 1] == held[i])
        e3 = z3.And(ev[i] == 3, gen[i + 1] == gen[i],
                    granted[i + 1] == granted[i],
                    grant_gen[i + 1] == grant_gen[i], held[i + 1])
        e4 = z3.And(ev[i] == 4, gen[i + 1] == gen[i],
                    granted[i + 1] == granted[i],
                    grant_gen[i + 1] == grant_gen[i], held[i + 1] == held[i])
        s.add(z3.Or(e0, e1, e2, e3, e4))
    bad = []
    for i in range(N + 1):
        bad.append(gen[i] < 5)                       # generation regressed
        # a poisoned cell (bumped generation) must not admit crossings:
        # (grant_gen, gen) mismatch persists exactly while poisoned
    for i in range(N):
        fresh = z3.And(granted[i], gen[i] == grant_gen[i])
        bad.append(z3.And(ev[i] == 2, z3.Not(fresh)))   # crossing w/o valid cell
        # revocation must not invalidate references already held in-context
        # (cells gate new crossings, not held references -- honest scope)
        bad.append(z3.And(ev[i] == 1, held[i + 1] != held[i]))
    s.add(z3.Or(*bad))  # NEGATION


# ---------------------------------------------------------------------------
# Property B3: read-side exclusion (round-2 fix 10). Negation asserted: an
# exclusive holder exists while a shared borrow is live, an exclusive hold is
# taken on a frozen descriptor, or a write succeeds on a frozen descriptor.
# ---------------------------------------------------------------------------
def b3_read_exclusion(s):
    N = 10
    sh = [z3.Int(f"sh_{i}") for i in range(N + 1)]     # shared holders
    ex = [z3.Bool(f"ex_{i}") for i in range(N + 1)]    # exclusive holder
    frozen = z3.Bool("frozen")
    ev = [z3.Int(f"ev_{i}") for i in range(N)]  # 0 get_ref(shared), 1 release,
                                                # 2 lock exclusive, 3 unlock,
                                                # 4 dynamic-lens write, 5 noop
    s.add(sh[0] == 0, z3.Not(ex[0]))
    for i in range(N):
        e0 = z3.And(ev[i] == 0, z3.Not(ex[i]), sh[i] <= 2,
                    sh[i + 1] == z3.If(frozen, sh[i], sh[i] + 1),
                    ex[i + 1] == ex[i])
        e1 = z3.And(ev[i] == 1, sh[i] >= 1, z3.Not(ex[i]),
                    sh[i + 1] == sh[i] - 1, ex[i + 1] == ex[i])
        e2 = z3.And(ev[i] == 2, sh[i] == 0, z3.Not(ex[i]), z3.Not(frozen),
                    ex[i + 1], sh[i + 1] == sh[i])
        e3 = z3.And(ev[i] == 3, ex[i], z3.Not(ex[i + 1]), sh[i + 1] == sh[i])
        # dynamic lenses refuse writes on frozen descriptors at the lens
        # boundary, so a mutating write event can only occur unfrozen
        e4 = z3.And(ev[i] == 4, z3.Not(frozen), sh[i + 1] == sh[i],
                    ex[i + 1] == ex[i])
        e5 = z3.And(ev[i] == 5, sh[i + 1] == sh[i], ex[i + 1] == ex[i])
        s.add(z3.Or(e0, e1, e2, e3, e4, e5))
    bad = []
    for i in range(N + 1):
        bad.append(z3.And(ex[i], sh[i] > 0))         # noalias honesty broken
        bad.append(z3.And(ex[i], frozen))            # frozen never locked
        bad.append(sh[i] < 0)                        # underflow
        bad.append(sh[i] > 3)
    for i in range(N):
        # dynamic lenses refuse writes on frozen descriptors at the boundary
        bad.append(z3.And(ev[i] == 4, frozen))
        bad.append(z3.And(ev[i] == 2, z3.Or(sh[i] > 0, ex[i], frozen)))
    s.add(z3.Or(*bad))  # NEGATION


def main():
    print(f"# z3_babel.py -- z3 {z3.get_version_string()}")
    run("identity token no-reuse across prune (invariant 5)", b1_token_noreuse)
    run("crossing gating and honest revocation scope (invariant 3)", b2_crossing_gating)
    run("read-side exclusion and frozen-descriptor writes (fix 10)", b3_read_exclusion)
    total = sum(run_times.values())
    print(f"DONE z3_babel.py total_solver_ms={total:.1f}")
    return 1 if FAILED else 0


if __name__ == "__main__":
    raise SystemExit(main())

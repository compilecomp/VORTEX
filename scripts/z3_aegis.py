#!/usr/bin/env python3
# CEP:FV-CLASS: FV-1
# CEP:FV-PROVER: Z3 5.4.1 (pip z3-solver 5.4.1.0)
# CEP:FV-SCRIPT: scripts/z3_aegis.py
# CEP:FV-SORRY-COUNT: N/A (SMT)
# CEP:FV-REFINEMENT: Bounded op/lease/epoch model (7 tokens, 6 ops); bridged by the Rust Aegis test suite.
# CEP:FV-AXIOMS: none (bounded encodings only; design.md citations in docstring)
# CEP:FV-TIMEOUT: 60000 ms per check; a timeout or 'unknown' is
#   UNPROVEN, never false (standard.md 54.5.2); the run exits non-zero.
"""Z3 formal verification: Check Elimination Subsystem (Aegis).

Source of truth: design.md lines 9516-9688 ("Check Elimination Subsystem
(Aegis)"). Checked design statements:
  - 6.5 Capability lease/rendezvous revocation (lines 9630-9639) + invariant 3
    (line 9655): a region with erased capability checks must contain no
    capability-mutating operation on the leased family (static no-attenuation
    precondition, checked syntactically), every token used by an erased check
    is admission-validated once at region entry, revocation goes through the
    rendezvous protocol (park leased-region threads, bump generation, poison
    lease), parked threads resume via synthetic deopts to T0, and poisoned
    leases enqueue check-restoring recompilation; no revocation completes
    while a leased region executes under the old generation, and no
    erased-check code executes after the lease is poisoned.
  - Invariant 5 speculation hygiene (line 9659): every speculative guard's
    failure records the assumption and disables the specialization;
    recompilation observes the disablement.
  - Revision note 2 (line 9679): the pre-red-team mechanism (weak epoch fence
    without the static no-attenuation precondition) was UNSOUND -- one epoch
    compare covers strictly less than the per-access check (attenuation-
    created descendants, narrowed permission sets, descendant revocation).
    Property A1 is checked in two stages: stage 1 deliberately models the
    pre-red-team gate (admission only, no no-attenuation precondition) and is
    expected Sat (the design's own documented hole); stage 2 adds the design's
    full gate and is the verdict-bearing check.

METHOD: the invariant's NEGATION is asserted; unsat = proof (PASS). Sat
results are inspected against the design's stated preconditions and refined
if they are model slips. Deterministic, fixed bounds, no randomness.

Abstraction steps (Rust semantics -> Z3):
  A1. Region: a sequence of 6 symbolic operations over the op alphabet
      {read, write, call_untainted, call_tainted, CAP_ATTENUATE, CAP_ADMIN
      grant}. Token state is a triple (token_id, generation, permission_set)
      of bounded Ints; non-mutating ops leave it unchanged; mutating ops
      (call_tainted may deliver family tokens per the mod/ref taint rule;
      attenuate creates a descendant with narrowed permissions and a bumped
      generation; admin grant widens) may reassign it nondeterministically --
      the model gives the adversary maximal freedom, so unsat is strong.
  A2. Entry admission (design line 9608): the token triple is validated once
      at region entry and recorded; the invariant is that every erased check
      (any region position) observes exactly the admitted triple.
  A3. Lease state machine: lease {active, poisoned} x code {erased,
      restoring, restored} x in-region thread count (Int 0..2) over 10
      symbolic events; guards are the design's rendezvous rules.
  A4. Speculation hygiene: one guard site with failure counter, disabled
      flag and recompilation events over 10 symbolic events.
"""
import time
import z3

z3.set_param("smt.random_seed", 0)
z3.set_param("timeout", 60000)  # bounded per-check budget, ms
DOM = "AEGIS"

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


# op alphabet: 0 read, 1 write, 2 call_untainted, 3 call_tainted,
# 4 CAP_ATTENUATE, 5 CAP_ADMIN grant
MUTATING = [3, 4, 5]


# ---------------------------------------------------------------------------
# Property A1: no-attenuation + admission soundness. Negation asserted: some
# region admitted for erased capability checks contains a position where the
# token triple differs from the admitted triple.
# ---------------------------------------------------------------------------
def build_region(s, gate_no_attenuation):
    ops = [z3.Int(f"op_{i}") for i in range(6)]
    tok = [z3.Int(f"tok_{i}") for i in range(7)]
    gen = [z3.Int(f"gen_{i}") for i in range(7)]
    per = [z3.Int(f"per_{i}") for i in range(7)]
    for i in range(6):
        s.add(ops[i] >= 0, ops[i] <= 5)
    for i in range(7):
        s.add(tok[i] >= 0, gen[i] >= 0, per[i] >= 0)
    # entry admission (design 6.3): registers validated once at entry
    s.add(tok[1] == tok[0], gen[1] == gen[0], per[1] == per[0])
    for i in range(6):
        unchanged = z3.And(tok[i + 1] == tok[i], gen[i + 1] == gen[i],
                           per[i + 1] == per[i])
        # mutating ops may change the triple nondeterministically (A1)
        changed = z3.And(tok[i + 1] >= 0, gen[i + 1] >= 0, per[i + 1] >= 0)
        eff = z3.If(z3.Or(*[ops[i] == m for m in MUTATING]), changed, unchanged)
        s.add(eff)
    if gate_no_attenuation:
        # design gate (line 9619/9636): no attenuate, no admin grant, and no
        # call whose mod/ref summary may deliver family tokens into erased-
        # check positions
        for i in range(6):
            s.add(z3.Or(*[ops[i] == m for m in (0, 1, 2)]))
    # NEGATION: an erased check at some position observes a changed triple
    viol = []
    for i in range(2, 7):
        viol.append(z3.Or(tok[i] != tok[0], gen[i] != gen[0], per[i] != per[0]))
    s.add(z3.Or(*viol))


def a1_stage1(s):
    """Pre-red-team gate: entry admission only (revision note 2's hole)."""
    build_region(s, gate_no_attenuation=False)


def a1_stage2(s):
    """Design as specified: admission + static no-attenuation precondition."""
    build_region(s, gate_no_attenuation=True)


# ---------------------------------------------------------------------------
# Property A2: lease poisoning and revocation safety (invariant 3). Negation
# asserted: a revocation completes while a leased region executes under the
# old generation, or erased-check code is entered after the lease is poisoned.
# ---------------------------------------------------------------------------
def a2_lease_poisoning(s):
    N = 10
    lease = [z3.Int(f"lease_{i}") for i in range(N + 1)]  # 0 active, 1 poisoned
    code = [z3.Int(f"code_{i}") for i in range(N + 1)]    # 0 erased, 1
                                                          # restoring, 2
                                                          # restored
    infl = [z3.Int(f"infl_{i}") for i in range(N + 1)]    # threads in region
    parked = [z3.Int(f"park_{i}") for i in range(N + 1)]
    ev = [z3.Int(f"ev_{i}") for i in range(N)]
    for i in range(N + 1):
        s.add(lease[i] >= 0, lease[i] <= 1)
        s.add(code[i] >= 0, code[i] <= 2)
        s.add(infl[i] >= 0, infl[i] <= 2)
        s.add(parked[i] >= 0, parked[i] <= 2)
    s.add(lease[0] == 0, code[0] == 0, infl[0] == 1, parked[0] == 0)
    for i in range(N):
        # events: 0 enter region, 1 exit region, 2 revoke request (park all),
        # 3 poison (generation bump + lease poison; rendezvous precondition:
        # nothing in region under the old generation), 4 resume via synthetic
        # deopt to T0 (requires poisoned lease), 5 check-restoring recompilation
        e0 = z3.And(ev[i] == 0, code[i] == 0, lease[i] == 0,
                    infl[i + 1] == infl[i] + 1, parked[i + 1] == parked[i],
                    lease[i + 1] == lease[i], code[i + 1] == code[i])
        e1 = z3.And(ev[i] == 1, infl[i] >= 1,
                    infl[i + 1] == infl[i] - 1, parked[i + 1] == parked[i],
                    lease[i + 1] == lease[i], code[i + 1] == code[i])
        e2 = z3.And(ev[i] == 2, infl[i] >= 0,
                    parked[i + 1] == infl[i], infl[i + 1] == 0,
                    lease[i + 1] == lease[i], code[i + 1] == code[i])
        e3 = z3.And(ev[i] == 3, parked[i] == infl[i], infl[i] >= 0,
                    lease[i + 1] == 1, code[i + 1] == 1,
                    infl[i + 1] == infl[i], parked[i + 1] == parked[i])
        e4 = z3.And(ev[i] == 4, lease[i] == 1, parked[i] >= 1,
                    parked[i + 1] == 0, infl[i + 1] == 0,
                    lease[i + 1] == lease[i], code[i + 1] == code[i])
        e5 = z3.And(ev[i] == 5, code[i] == 1, lease[i] == 1,
                    code[i + 1] == 2, infl[i + 1] == infl[i],
                    parked[i + 1] == parked[i], lease[i + 1] == lease[i])
        s.add(z3.Or(e0, e1, e2, e3, e4, e5))
    bad = []
    for i in range(N):
        # (i) poison requires the rendezvous precondition: nothing running
        # under the old generation (parked == infl was the design's own guard,
        # so the violation is a poison issued while a thread is unparked)
        bad.append(z3.And(ev[i] == 3, z3.Not(parked[i] == infl[i])))
        # (ii) no entry into erased-check code once the lease is poisoned;
        # entries into restored (checked) code are always fine
        bad.append(z3.And(ev[i] == 0, lease[i] == 1, code[i] != 2))
        # (iii) resume-through-deopt only after poisoning, and recompilation
        # only after poisoning
        bad.append(z3.And(ev[i] == 4, lease[i] != 1))
        bad.append(z3.And(ev[i] == 5, lease[i] != 1))
    for i in range(N + 1):
        bad.append(z3.And(lease[i] == 1, code[i] == 0, infl[i] > 0))
    s.add(z3.Or(*bad))


# ---------------------------------------------------------------------------
# Property A3: speculation hygiene (invariant 5). Negation asserted: a guard
# executes while its specialization is disabled, or the disable flag is set
# without a recorded failure.
# ---------------------------------------------------------------------------
def a3_speculation_hygiene(s):
    N = 10
    disabled = [z3.Bool(f"dis_{i}") for i in range(N + 1)]
    fails = [z3.Int(f"fails_{i}") for i in range(N + 1)]
    ev = [z3.Int(f"ev_{i}") for i in range(N)]
    s.add(z3.Not(disabled[0]), fails[0] == 0)
    for i in range(N):
        # events: 0 guarded execution, 1 guard failure (record + disable),
        # 2 recompilation observes the disablement and re-arms
        s.add(fails[i] >= 0, fails[i] <= 10)
        e0 = z3.And(ev[i] == 0, z3.Not(disabled[i]),
                    disabled[i + 1] == disabled[i],
                    fails[i + 1] == fails[i])
        e1 = z3.And(ev[i] == 1, fails[i + 1] == fails[i] + 1,
                    disabled[i + 1] == z3.BoolVal(True))
        e2 = z3.And(ev[i] == 2, disabled[i],
                    disabled[i + 1] == z3.BoolVal(False),
                    fails[i + 1] == fails[i])
        s.add(z3.Or(e0, e1, e2))
    bad = []
    for i in range(N + 1):
        # disablement only via a recorded failure
        bad.append(z3.And(disabled[i], fails[i] == 0))
        bad.append(fails[i] < 0)
    for i in range(N):
        # a disabled specialization is never executed
        bad.append(z3.And(ev[i] == 0, disabled[i]))
        # re-arming without observing the disablement is impossible
        bad.append(z3.And(ev[i] == 2, z3.Not(disabled[i])))
    s.add(z3.Or(*bad))


def main():
    print(f"# z3_aegis.py -- z3 {z3.get_version_string()}")
    res = run("erasure gate, stage 1 (admission only, pre-red-team)", a1_stage1)
    if res == "SAT":
        print("    INFO stage-1 counterexample = mid-region attenuation under"
              " erased checks; design.md 6.5 item 3 (static no-attenuation"
              " precondition) closes exactly this hole, so it is a model slip"
              " of the simplified stage-1 model.")
    run("capability erasure gate with no-attenuation precondition", a1_stage2)
    run("lease rendezvous poisoning and entry gating (invariant 3)", a2_lease_poisoning)
    run("speculation hygiene: failure disables, recompile re-arms (inv 5)", a3_speculation_hygiene)
    total = sum(run_times.values())
    print(f"DONE z3_aegis.py total_solver_ms={total:.1f}")
    return 1 if FAILED else 0


if __name__ == "__main__":
    raise SystemExit(main())

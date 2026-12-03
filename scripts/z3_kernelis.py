#!/usr/bin/env python3
# CEP:FV-CLASS: FV-1
# CEP:FV-PROVER: Z3 5.4.1 (pip z3-solver 5.4.1.0)
# CEP:FV-SCRIPT: scripts/z3_kernelis.py
# CEP:FV-SORRY-COUNT: N/A (SMT)
# CEP:FV-REFINEMENT: Bounded quarantine/quantum model; heapless admission cross-check covers one fixed call graph; bridged by the Rust Kernelis test suite.
# CEP:FV-AXIOMS: none (bounded encodings only; design.md citations in docstring)
# CEP:FV-TIMEOUT: 60000 ms per check; a timeout or 'unknown' is
#   UNPROVEN, never false (standard.md 54.5.2); the run exits non-zero.
"""Z3 formal verification: Embeddable JIT Interface Subsystem (Kernelis).

Source of truth: design.md lines 9316-9514 ("Embeddable JIT Interface
Subsystem (Kernelis)"). Checked design statements:
  - 6.7 Budget and quarantine (line 9467) + invariant 2 (line 9479) + failure
    behavior (line 9395): a compilation whose deadline expired before
    COMPLETED is quarantined (NOT installed) unless the host opted into
    install-on-timeout; overruns return VORTEX_ERR_TIMEOUT; worst-case
    overshoot is one checkpoint quantum, and the quantum is capped so that
    quantum x B_k <= 10% of b_E.
  - 6.4 heapless mode (line 9432) + invariant 4 (line 9483): the allocation-
    effect check admits a function as no_alloc only if it has no allocating
    opcode, no always-tainting dynamic opcode, and every statically resolvable
    call target is itself no_alloc (cross-unit export tables); unresolvable
    register-indirect calls are rejected in strict mode or approved into the
    runtime-deny path. Heapless mode therefore executes no allocation outside
    the approved-deny sites.
  - 6.6 code lifetime (line 9463) + invariant 7 (line 9489): retired code is
    reclaimed only after grace expiry under the quiescent-state protocol (two
    quiet q_E epochs after retirement); a frame executing retired-but-
    unreclaimed code is safe; reclamation never precedes grace expiry.

METHOD: the invariant's NEGATION is asserted; unsat = proof (PASS). Sat
results are inspected against the design's preconditions and refined if they
are model slips. Deterministic, fixed bounds, no randomness.

Abstraction steps (Rust semantics -> Z3):
  A1. Compile timeline: 5 symbolic checkpoint steps with per-step booleans
      finish_i (compilation emits code at this checkpoint) and late_i (the
      in-checkpoint deadline check observes an expired clock -- the owned
      amendment places the deadline evaluation INSIDE the interruption
      checkpoints). Outcome fields (status, installed, quarantined) are
      defined compositionally from the final (done, expired) state and the
      host's opt_in flag, following the design rules verbatim.
  A2. Overshoot: deadline d (Int ns), checkpoint quantum q (Int ns);
      overshoot = q * ceil(d / q) - d. The cap rule quantum * B_k <= 10% b_E
      bounds overshoot in wall-clock terms.
  A3. Heapless checker: 7 functions, fixed call graph (including one call
      cycle to exercise the greatest-fixpoint elimination), symbolic per-
      function attributes (allocating opcode, tainting dynamic opcode,
      unresolvable indirect call). The verifier's elimination algorithm
      (start all admitted, kill violators and their callers, 7 rounds) is
      cross-validated against an independently written declarative
      bad-reachability recursion of depth 7; unsat proves the checker admits
      only functions with no reachable allocation source (strict mode).
  A4. Lifetime: per-code state (retired, reclaimed, frames 0..2, quiet-epoch
      counter) over 10 symbolic events with the design's guards.
"""
import time
import z3

z3.set_param("smt.random_seed", 0)
z3.set_param("timeout", 60000)  # bounded per-check budget, ms
DOM = "KERNELIS"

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
# Property K1: quarantine XOR opt-in install. Negation asserted: an expired
# compile is reported OK, or installed while quarantined, or installed
# without opt-in, or a completed in-budget compile is quarantined.
# ---------------------------------------------------------------------------
def k1_quarantine(s):
    C = 5
    done = [z3.Bool(f"done_{i}") for i in range(C + 1)]
    expired = [z3.Bool(f"exp_{i}") for i in range(C + 1)]
    finish = [z3.Bool(f"fin_{i}") for i in range(C)]
    late = [z3.Bool(f"late_{i}") for i in range(C)]
    opt_in = z3.Bool("opt_in")
    status = z3.Int("status")        # 0 = VORTEX_OK, 1 = VORTEX_ERR_TIMEOUT
    installed = z3.Bool("installed")
    quarantined = z3.Bool("quarantined")
    s.add(z3.Not(done[0]), z3.Not(expired[0]))
    for i in range(C):
        # the deadline check runs inside the checkpoint (owned amendment)
        s.add(done[i + 1] == z3.Or(done[i], finish[i]))
        s.add(expired[i + 1] == z3.Or(expired[i], late[i]))
    done_f, exp_f = done[C], expired[C]
    # call totality (model scope): vortex_compile terminates either completed
    # or stopped by the in-checkpoint deadline check; compile-failure statuses
    # (VORTEX_ERR_COMPILE) are outside this property's OK-vs-TIMEOUT scope.
    s.add(z3.Or(done_f, exp_f))
    # outcome rules, design 6.7 / failure-behavior table (line 9395):
    # - completed within budget: VORTEX_OK, installed, never quarantined
    # - deadline expired before COMPLETED: VORTEX_ERR_TIMEOUT; quarantined
    #   (not installed) unless the host opted into install-on-timeout
    s.add(status == z3.If(exp_f, 1, 0))
    s.add(installed == z3.And(done_f, z3.Or(z3.Not(exp_f), opt_in)))
    s.add(quarantined == z3.And(exp_f, z3.Not(z3.And(done_f, opt_in))))
    bad = z3.Or(
        z3.And(status == 0, exp_f),                    # (b) OK despite expiry
        z3.And(installed, quarantined),                # (c) never both
        z3.And(installed, exp_f, z3.Not(opt_in)),      # (a) silent install
        z3.And(quarantined, z3.Not(exp_f)),            # quarantine w/o overrun
        z3.And(status == 0, z3.Not(done_f)),           # OK without completion
        z3.And(status == 1, z3.Not(exp_f)),            # TIMEOUT without overrun
        z3.And(installed, z3.Not(done_f)),             # install of nothing
    )
    s.add(bad)  # NEGATION


# ---------------------------------------------------------------------------
# Property K2: overshoot cap. Negation asserted: some (d, q, B, b) satisfying
# the cap rule has overshoot >= one quantum or overshoot x B >= 10% of b_E.
# ---------------------------------------------------------------------------
def k2_overshoot(s):
    d = z3.Int("d")   # deadline in ns from compile start, 1..10^7
    q = z3.Int("q")   # checkpoint quantum in ns, 1..10^6
    B = z3.Int("B")   # tier budget constant ns/node, 1..10^4
    b = z3.Int("b")   # environment budget b_E, 1..10^9
    s.add(d >= 1, d <= 10000000)
    s.add(q >= 1, q <= 1000000)
    s.add(B >= 1, B <= 10000)
    s.add(b >= 1, b <= 1000000000)
    s.add(q * B <= b / 10)             # the design's cap rule (int div: b/10)
    ceil_dq = (d + q - 1) / q          # first checkpoint at q * ceil(d/q)
    overshoot = q * ceil_dq - d        # worst-case lateness of the check
    s.add(z3.Or(
        overshoot >= q,                # more than one quantum late
        overshoot < 0,                 # check fired before the deadline
        overshoot * B >= b / 10,       # budget-relative bound broken
    ))  # NEGATION


# ---------------------------------------------------------------------------
# Property K3: heapless admission soundness (invariant 4). Negation asserted:
# the unit-level checker admits a function although an allocating or tainting
# source, or an unresolvable call site, is reachable over resolved calls.
# ---------------------------------------------------------------------------
def k3_heapless(s):
    F = 7
    EDGES = {0: [1, 2], 1: [3], 2: [3], 3: [4], 4: [3, 5], 5: [], 6: []}
    alloc = [z3.Bool(f"al_{f}") for f in range(F)]
    taint = [z3.Bool(f"ta_{f}") for f in range(F)]
    unres = [z3.Bool(f"un_{f}") for f in range(F)]  # register-indirect site
    # strict heapless mode: unresolvable sites are rejected (design 6.4)
    viol = [z3.Or(alloc[f], taint[f], unres[f]) for f in range(F)]
    # verifier algorithm: greatest-fixpoint elimination, 7 rounds (>= |F|)
    adm = [[z3.Bool(f"adm_{r}_{f}") for f in range(F)] for r in range(F + 1)]
    for f in range(F):
        s.add(adm[0][f])  # start optimistic, eliminate violators
    for r in range(F):
        for f in range(F):
            callees_ok = z3.And(*[adm[r][g] for g in EDGES[f]]) if EDGES[f] \
                else z3.BoolVal(True)
            s.add(adm[r + 1][f] == z3.And(z3.Not(viol[f]), callees_ok))
    # declarative ground truth: bad-reachability over resolved edges, depth 7
    def bad(f, depth):
        if depth == 0:
            return z3.BoolVal(False)
        opts = [viol[f]]
        for g in EDGES[f]:
            opts.append(bad(g, depth - 1))
        return z3.Or(*opts)
    badv = []
    for f in range(F):
        # NEGATION: admitted by the checker but bad per ground truth
        badv.append(z3.And(adm[F][f], bad(f, F)))
        # and conversely: not admitted although clean (checker completeness)
        badv.append(z3.And(z3.Not(adm[F][f]), z3.Not(bad(f, F))))
    s.add(z3.Or(*badv))


# ---------------------------------------------------------------------------
# Property K4: lifetime safety (invariant 7). Negation asserted: code is
# reclaimed before grace expiry (two quiet epochs after retirement), while
# frames still execute it, or twice.
# ---------------------------------------------------------------------------
def k4_grace(s):
    N = 10
    retired = [z3.Bool(f"ret_{i}") for i in range(N + 1)]
    reclaimed = [z3.Bool(f"rcl_{i}") for i in range(N + 1)]
    frames = [z3.Int(f"fr_{i}") for i in range(N + 1)]
    quiet = [z3.Int(f"q_{i}") for i in range(N + 1)]   # quiet epochs since
    qret = [z3.Int(f"qr_{i}") for i in range(N + 1)]   # retirement epoch
    ev = [z3.Int(f"ev_{i}") for i in range(N)]
    s.add(z3.Not(retired[0]), z3.Not(reclaimed[0]), frames[0] == 0, quiet[0] == 0)
    s.add(qret[0] == 0)
    for i in range(N):
        # events: 0 frame enter, 1 frame exit, 2 retire, 3 quiet epoch tick
        # (all executing threads passed an execute boundary: requires no
        # frames in this code), 4 reclaim (residency-gated + grace-gated)
        e0 = z3.And(ev[i] == 0, z3.Not(reclaimed[i]), frames[i] <= 1,
                    frames[i + 1] == frames[i] + 1, retired[i + 1] == retired[i],
                    reclaimed[i + 1] == reclaimed[i], quiet[i + 1] == quiet[i],
                    qret[i + 1] == qret[i])
        e1 = z3.And(ev[i] == 1, frames[i] >= 1,
                    frames[i + 1] == frames[i] - 1, retired[i + 1] == retired[i],
                    reclaimed[i + 1] == reclaimed[i], quiet[i + 1] == quiet[i],
                    qret[i + 1] == qret[i])
        e2 = z3.And(ev[i] == 2, z3.Not(retired[i]), retired[i + 1],
                    reclaimed[i + 1] == reclaimed[i], frames[i + 1] == frames[i],
                    quiet[i + 1] == quiet[i], qret[i + 1] == quiet[i])
        e3 = z3.And(ev[i] == 3, frames[i] == 0, quiet[i + 1] == quiet[i] + 1,
                    frames[i + 1] == frames[i], retired[i + 1] == retired[i],
                    reclaimed[i + 1] == reclaimed[i], qret[i + 1] == qret[i])
        e4 = z3.And(ev[i] == 4, retired[i], z3.Not(reclaimed[i]),
                    frames[i] == 0, quiet[i] - qret[i] >= 2,
                    reclaimed[i + 1], frames[i + 1] == frames[i],
                    retired[i + 1] == retired[i], quiet[i + 1] == quiet[i],
                    qret[i + 1] == qret[i])
        s.add(z3.Or(e0, e1, e2, e3, e4))
    bad = []
    for i in range(N):
        # reclaim requires retirement, zero frames and grace expiry
        bad.append(z3.And(ev[i] == 4,
                          z3.Not(z3.And(retired[i], frames[i] == 0,
                                        quiet[i] - qret[i] >= 2))))
    for i in range(N + 1):
        bad.append(z3.And(reclaimed[i], z3.Not(retired[i])))   # order
        bad.append(z3.And(reclaimed[i], frames[i] > 0))        # live frames
        bad.append(z3.And(reclaimed[i], quiet[i] - qret[i] < 2))  # grace
        bad.append(frames[i] < 0)
    s.add(z3.Or(*bad))  # NEGATION


def main():
    print(f"# z3_kernelis.py -- z3 {z3.get_version_string()}")
    run("timeout quarantine XOR opt-in install (invariant 2)", k1_quarantine)
    run("checkpoint overshoot and quantum cap", k2_overshoot)
    run("heapless admission soundness, strict mode (invariant 4)", k3_heapless)
    run("grace-protocol reclamation gating (invariant 7)", k4_grace)
    total = sum(run_times.values())
    print(f"DONE z3_kernelis.py total_solver_ms={total:.1f}")
    return 1 if FAILED else 0


if __name__ == "__main__":
    raise SystemExit(main())

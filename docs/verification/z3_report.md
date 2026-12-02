# Z3 Formal Verification Report

Machine-checked encodings of the safety-critical validity invariants stated
in `design.md`, written as deterministic Python scripts against
[z3-solver](https://pypi.org/project/z3-solver/) 5.4.1. Every script asserts
the NEGATION of a design invariant and asks the solver for a model; `unsat`
is a proof of the invariant relative to the encoded abstraction. Scripts
live in `scripts/z3_*.py`, one per subsystem, each self-contained and
runnable with `python3 scripts/z3_<name>.py` (total solver time about
0.22 s; every run is deterministic, no randomness).

## Results

27 proofs (unsat) and 4 documented satisfiable checks across 9 subsystems.

| Subsystem | Property (design reference) | Verdict | Solver time |
|---|---|---|---|
| tier | state machine closure over promote/deopt/force edges | unsat | 38.2 ms |
| tier | budget and threshold numeric caps | unsat | 2.2 ms |
| tier | pass complexity classification | unsat | 0.7 ms |
| dice | version pinning and pruning discipline (invariant 4) | unsat | 0.5 ms |
| dice | tracked-read totality via red propagation (invariant 2) | unsat | 0.4 ms |
| dice | delta totality and kill degradation (invariant 5) | unsat | 0.8 ms |
| dice | overhead cap and break-even gate (invariant 6 + 6.9) | unsat | 0.7 ms |
| dualis | guarded-entry totality, stage 1 (no re-qualification) | sat, documented | 3.3 ms |
| dualis | guarded-entry totality with re-qualification (invariant 2) | unsat | 2.7 ms |
| dualis | ledger epoch monotonicity and dispatch consistency | unsat | 4.9 ms |
| dualis | TA tier integration (stepwise, no budget demotion) | unsat | 15.7 ms |
| kernelis | timeout quarantine XOR opt-in install (invariant 2) | unsat | 4.0 ms |
| kernelis | checkpoint overshoot and quantum cap | unsat | 4.0 ms |
| kernelis | heapless admission soundness, strict mode (invariant 4) | unsat | 1.2 ms |
| kernelis | grace-protocol reclamation gating (invariant 7) | unsat | 10.5 ms |
| aegis | capability erasure gate, stage 1 (pre-red-team) | sat, documented | 2.8 ms |
| aegis | capability erasure gate with no-attenuation precondition | unsat | 2.4 ms |
| aegis | lease rendezvous poisoning and entry gating (invariant 3) | unsat | 39.1 ms |
| aegis | speculation hygiene: failure disables, recompile re-arms (invariant 5) | unsat | 3.6 ms |
| chronon | replay prefix consistency: identical logs (invariant 2) | unsat | 0.3 ms |
| chronon | replay prefix consistency: shared 4-event prefix | unsat | 0.2 ms |
| chronon | undo-log reverse-order inverse restores pre-segment state (6.5) | unsat | 13.1 ms |
| chronon | loud failure: no replay past corruption or failure mark (invariant 5) | unsat | 1.3 ms |
| chronon | INFO non-vacuity: suffix divergence reachable | sat, witness | 0.6 ms |
| chronon | INFO non-vacuity: forward segment changes the heap | sat, witness | 2.0 ms |
| babel | identity token no-reuse across prune (invariant 5) | unsat | 19.0 ms |
| babel | crossing gating and honest revocation scope (invariant 3) | unsat | 4.5 ms |
| babel | read-side exclusion and frozen-descriptor writes (fix 10) | unsat | 11.6 ms |
| phoenix | migration decision totality and no-monitor-migration (inv 1, 5) | unsat | 1.7 ms |
| phoenix | INFO non-vacuity: certified monitor-free frame maps | sat, witness | 0.8 ms |
| phoenix | residency monotonicity, reclaim gating, DICE pin (6.8) | unsat | 6.5 ms |
| phoenix | swap serialization with drain (6.8) | unsat | 5.9 ms |

## The four satisfiable checks

Two stage-1 counterexamples are kept on purpose: they reproduce, in the
encoded model, exactly the holes the design's own red-team round closed
(Dualis: a sealed entry site under an open world without re-qualification;
Aegis: an erasure gate without the no-attenuation precondition). Their
stage-2 encodings, which add the design's actual preconditions, are unsat.
This demonstrates the properties have teeth. The remaining two sats are
labeled INFO non-vacuity witnesses: they exhibit concrete models showing
the negated properties are satisfiable in reachable states, so the paired
unsat proofs are not vacuous.

## Method

Each script models the relevant state space with Z3 sorts, integers, and
uninterpreted functions (tier counts, DAG shapes, event horizons, undo-log
cells, epoch counters). The invariant is asserted in negated form; the
solver is asked for a model. For guarded/historical properties the script
encodes a stage 1 (precondition-free) and a stage 2 (with the design's
guards) version. Every abstraction step is documented in script comments
with design.md citations. Model-slip protocol: a sat result was first
checked for reachability under the design's stated preconditions; encoding
slips were fixed in the model (for example the Chronon undo-log pre-image
uses an explicit Or-over-cells encoding instead of a Z3 term used as a
Python list index), never by weakening the property.

## Limitations

The encodings are bounded-state mathematical models of the documented
semantics, not line-level proofs of the Rust implementation: tier counts,
DAG sizes, and event horizons are fixed; Chronon determinism is proven
relative to `step` being a functional transition; the Kernelis heapless
ground-truth cross-check covers one fixed call graph; PASS results hold
relative to the documented abstractions. End-to-end guarantee comes from
the Rust test suites (299 tests workspace-wide) plus these models.

## Reproduce

```
python3 scripts/z3_tier.py        # or any scripts/z3_*.py
```

Each script prints one verdict line per property with its solver time and
exits 0.

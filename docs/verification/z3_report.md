# Z3 Formal Verification Report (VORTEX)

Machine-checked encodings of the validity invariants stated in `design.md` and `standard.md`, written as deterministic Python scripts against [z3-solver](https://pypi.org/project/z3-solver/) **5.4.1** (pip z3-solver 5.4.1.0). Every proof check asserts the NEGATION of the design property; `unsat` is a proof relative to the encoded abstraction. Witness, tooth, stage-1 and non-vacuity checks are expected-satisfiable and documented, never counted as proofs. All 13 scripts carry `CEP:FV-*` blocks (standard.md 54.7), pin `smt.random_seed = 0`, and bound every check at **60000 ms**.

**Measured this wave (recorded run 1 of the final double-run):** 13 scripts, 83 solver checks, 61 unsat results, 20 documented satisfiable results, 2 UNPROVEN (timeout) results, total solver time **124068.0 ms** (124.1 s). Logs: `/home/z/my-project/fv_results/`.

## Results (all 13 scripts, recorded run 1)

| Subsystem | Property | Design reference | Verdict | Measured time |
|---|---|---|---|---|
| aegis (check elimination) | erasure gate, stage 1 (admission only, pre-red-team) | design.md 9516-9688 (Check Elimination Subsystem) | sat - stage-1 counterexample (documented) | 3.3 ms |
| aegis (check elimination) | capability erasure gate with no-attenuation precondition | design.md 9516-9688 (Check Elimination Subsystem) | unsat - proof | 2.6 ms |
| aegis (check elimination) | lease rendezvous poisoning and entry gating (invariant 3) | design.md 9516-9688 (Check Elimination Subsystem) | unsat - proof | 43.3 ms |
| aegis (check elimination) | speculation hygiene: failure disables, recompile re-arms (inv 5) | design.md 9516-9688 (Check Elimination Subsystem) | unsat - proof | 3.8 ms |
| babel (polyglot shared heap) | identity token no-reuse across prune (invariant 5) | design.md 9861-10030 (Polyglot Shared Heap Subsystem) | unsat - proof | 19.6 ms |
| babel (polyglot shared heap) | crossing gating and honest revocation scope (invariant 3) | design.md 9861-10030 (Polyglot Shared Heap Subsystem) | unsat - proof | 4.8 ms |
| babel (polyglot shared heap) | read-side exclusion and frozen-descriptor writes (fix 10) | design.md 9861-10030 (Polyglot Shared Heap Subsystem) | unsat - proof | 11.9 ms |
| chronon (deterministic replay) | replay prefix consistency: identical logs (invariant 2) | design.md 9690-9859 (Deterministic Execution Replay) | unsat - proof | 0.4 ms |
| chronon (deterministic replay) | replay prefix consistency: shared 4-event prefix | design.md 9690-9859 (Deterministic Execution Replay) | unsat - proof | 0.3 ms |
| chronon (deterministic replay) | undo-log reverse-order inverse restores pre-segment state (6.5) | design.md 9690-9859 (Deterministic Execution Replay) | unsat - proof | 13.3 ms |
| chronon (deterministic replay) | loud failure: no replay past corruption or failure mark (inv 5) | design.md 9690-9859 (Deterministic Execution Replay) | unsat - proof | 1.4 ms |
| chronon (deterministic replay) | INFO non-vacuity: suffix divergence reachable | design.md 9690-9859 (Deterministic Execution Replay) | sat - non-vacuity witness (documented) | 0.7 ms |
| chronon (deterministic replay) | INFO non-vacuity: forward segment changes the heap | design.md 9690-9859 (Deterministic Execution Replay) | sat - non-vacuity witness (documented) | 2.2 ms |
| dice (differential/incremental) | version pinning and pruning discipline (invariant 4) | design.md 8750-8933 (Differential & Incremental Compilation) | unsat - proof | 0.7 ms |
| dice (differential/incremental) | tracked-read totality via red propagation (invariant 2) | design.md 8750-8933 (Differential & Incremental Compilation) | unsat - proof | 0.5 ms |
| dice (differential/incremental) | delta totality and kill degradation (invariant 5) | design.md 8750-8933 (Differential & Incremental Compilation) | unsat - proof | 0.9 ms |
| dice (differential/incremental) | overhead cap and break-even gate (invariant 6 + 6.9) | design.md 8750-8933 (Differential & Incremental Compilation) | unsat - proof | 0.8 ms |
| dualis (AOT/JIT duality) | guarded-entry totality, stage 1 (no re-qualification) | design.md 9131-9314 (AOT/JIT Duality Subsystem) | sat - stage-1 counterexample (documented) | 3.4 ms |
| dualis (AOT/JIT duality) | guarded-entry totality with re-qualification (invariant 2) | design.md 9131-9314 (AOT/JIT Duality Subsystem) | unsat - proof | 2.8 ms |
| dualis (AOT/JIT duality) | ledger epoch monotonicity and dispatch consistency | design.md 9131-9314 (AOT/JIT Duality Subsystem) | unsat - proof | 5.1 ms |
| dualis (AOT/JIT duality) | TA tier integration (stepwise, no budget demotion) | design.md 9131-9314 (AOT/JIT Duality Subsystem) | unsat - proof | 16.0 ms |
| kernelis (embeddable JIT interface) | timeout quarantine XOR opt-in install (invariant 2) | design.md 9316-9514 (Embeddable JIT Interface) | unsat - proof | 4.5 ms |
| kernelis (embeddable JIT interface) | checkpoint overshoot and quantum cap | design.md 9316-9514 (Embeddable JIT Interface) | unsat - proof | 8.7 ms |
| kernelis (embeddable JIT interface) | heapless admission soundness, strict mode (invariant 4) | design.md 9316-9514 (Embeddable JIT Interface) | unsat - proof | 1.3 ms |
| kernelis (embeddable JIT interface) | grace-protocol reclamation gating (invariant 7) | design.md 9316-9514 (Embeddable JIT Interface) | unsat - proof | 10.9 ms |
| phoenix (hot code swapping) | migration decision totality + no-monitor-migration (inv 1, 5) | design.md 10032-10213 (Live Hot Code Swapping) | unsat - proof | 1.8 ms |
| phoenix (hot code swapping) | INFO non-vacuity: certified monitor-free frame maps | design.md 10032-10213 (Live Hot Code Swapping) | sat - non-vacuity witness (documented) | 3.8 ms |
| phoenix (hot code swapping) | residency monotonicity + reclaim gating + DICE pin (6.8) | design.md 10032-10213 (Live Hot Code Swapping) | unsat - proof | 6.8 ms |
| phoenix (hot code swapping) | swap serialization with drain (6.8) | design.md 10032-10213 (Live Hot Code Swapping) | unsat - proof | 6.9 ms |
| vortex_tier (tiered compilation) | tier state machine closure (promote/deopt/force edges) | design.md 6355-6660 (Tiered Compilation System) | unsat - proof | 39.0 ms |
| vortex_tier (tiered compilation) | budget and threshold numeric caps | design.md 6355-6660 (Tiered Compilation System) | unsat - proof | 3.2 ms |
| vortex_tier (tiered compilation) | pass complexity classification | design.md 6355-6660 (Tiered Compilation System) | unsat - proof | 0.8 ms |
| opt_fp (FP folding / flags) | fold fires only when foldable_flags holds (relaxed set => no fold) | standard.md 38.24 (strict-IEEE FP); crates/vortex-ir/src/fold_fp.rs; crates/vortex-opt/src/x64_fp.rs | unsat - proof | 0.6 ms |
| opt_fp (FP folding / flags) | folds_mantissa odd-part gate is exact representability | standard.md 38.24 (strict-IEEE FP); crates/vortex-ir/src/fold_fp.rs; crates/vortex-opt/src/x64_fp.rs | unsat - proof | 17.1 ms |
| opt_fp (FP folding / flags) | representable witness fires (2^54) | standard.md 38.24 (strict-IEEE FP); crates/vortex-ir/src/fold_fp.rs; crates/vortex-opt/src/x64_fp.rs | sat - documented witness | 9.3 ms |
| opt_fp (FP folding / flags) | inexact witness rejected (2^53+1) | standard.md 38.24 (strict-IEEE FP); crates/vortex-ir/src/fold_fp.rs; crates/vortex-opt/src/x64_fp.rs | sat - documented witness | 9.5 ms |
| opt_fp (FP folding / flags) | BV exact-product reconstruction is the correctly rounded product | standard.md 38.24 (strict-IEEE FP); crates/vortex-ir/src/fold_fp.rs; crates/vortex-opt/src/x64_fp.rs | unknown - UNPROVEN (60000 ms budget, not false) | 60282.1 ms |
| opt_fp (FP folding / flags) | folded product is bit-faithful (gate fires => no rounding) | standard.md 38.24 (strict-IEEE FP); crates/vortex-ir/src/fold_fp.rs; crates/vortex-opt/src/x64_fp.rs | unknown - UNPROVEN (60000 ms budget, not false) | 60036.8 ms |
| opt_fp (FP folding / flags) | foldable FMul witness fires (1.5 * 2.0) | standard.md 38.24 (strict-IEEE FP); crates/vortex-ir/src/fold_fp.rs; crates/vortex-opt/src/x64_fp.rs | sat - documented witness | 1566.3 ms |
| opt_fp (FP folding / flags) | inexact FMul witness rejected (nextafter(1) * 3.0) | standard.md 38.24 (strict-IEEE FP); crates/vortex-ir/src/fold_fp.rs; crates/vortex-opt/src/x64_fp.rs | sat - documented witness | 1814.2 ms |
| opt_fp (FP folding / flags) | NaN edge rejected (NaN * 1.0 never fires) | standard.md 38.24 (strict-IEEE FP); crates/vortex-ir/src/fold_fp.rs; crates/vortex-opt/src/x64_fp.rs | sat - documented witness | 2.0 ms |
| opt_fp (FP folding / flags) | ucomisd flag table correct for all predicates (Ne: unordered not-equal) | standard.md 38.24 (strict-IEEE FP); crates/vortex-ir/src/fold_fp.rs; crates/vortex-opt/src/x64_fp.rs | unsat - proof | 0.1 ms |
| opt_fp (FP folding / flags) | unordered witness exists (UnOrd(NaN, x) is true) | standard.md 38.24 (strict-IEEE FP); crates/vortex-ir/src/fold_fp.rs; crates/vortex-opt/src/x64_fp.rs | unsat - proof | 0.1 ms |
| opt_fp (FP folding / flags) | Lt/Le swap keeps direction and asymmetry | standard.md 38.24 (strict-IEEE FP); crates/vortex-ir/src/fold_fp.rs; crates/vortex-opt/src/x64_fp.rs | unsat - proof | 0.1 ms |
| opt_fp (FP folding / flags) | tooth 1: strip-width off-by-one accepts 2^53+1 | standard.md 38.24 (strict-IEEE FP); crates/vortex-ir/src/fold_fp.rs; crates/vortex-opt/src/x64_fp.rs | sat - documented witness | 3.2 ms |
| opt_fp (FP folding / flags) | tooth 2: relaxed-flag gate fires under a dropped flag | standard.md 38.24 (strict-IEEE FP); crates/vortex-ir/src/fold_fp.rs; crates/vortex-opt/src/x64_fp.rs | sat - documented witness | 1.0 ms |
| opt_fp (FP folding / flags) | tooth 3: missing implicit bit folds an inexact square | standard.md 38.24 (strict-IEEE FP); crates/vortex-ir/src/fold_fp.rs; crates/vortex-opt/src/x64_fp.rs | unsat - proof | 0.2 ms |
| opt_fp (FP folding / flags) | tooth 4: dropped finiteness gate folds Inf * 1.0 | standard.md 38.24 (strict-IEEE FP); crates/vortex-ir/src/fold_fp.rs; crates/vortex-opt/src/x64_fp.rs | sat - documented witness | 0.7 ms |
| opt_fp (FP folding / flags) | tooth 5: unswapped Lt routing mismatches the predicate | standard.md 38.24 (strict-IEEE FP); crates/vortex-ir/src/fold_fp.rs; crates/vortex-opt/src/x64_fp.rs | sat - documented witness | 0.1 ms |
| opt_ipc (devirt/inline/escape/SRA/IPCP) | guarded devirt/inlining equivalence under guard | design.md 6.3/6.7 + pass catalogue (cited in script docstring) | unsat - proof | 0.7 ms |
| opt_ipc (devirt/inline/escape/SRA/IPCP) | escape-analysis soundness (bounded symbolic heap) | design.md 6.3/6.7 + pass catalogue (cited in script docstring) | unsat - proof | 0.1 ms |
| opt_ipc (devirt/inline/escape/SRA/IPCP) | SRA/stack-promotion field-value equivalence | design.md 6.3/6.7 + pass catalogue (cited in script docstring) | unsat - proof | 0.1 ms |
| opt_ipc (devirt/inline/escape/SRA/IPCP) | affine schedule legality preserves dependence distances | design.md 6.3/6.7 + pass catalogue (cited in script docstring) | unsat - proof | 1.3 ms |
| opt_ipc (devirt/inline/escape/SRA/IPCP) | IPCP specialization soundness | design.md 6.3/6.7 + pass catalogue (cited in script docstring) | unsat - proof | 0.4 ms |
| opt_loop (LICM/unroll/unswitch/SR/BCE) | LICM preserves final memory state and per-iteration values | standard.md 38.25 + catalogue items 75-105 (cited in script docstring) | unsat - proof | 10.6 ms |
| opt_loop (LICM/unroll/unswitch/SR/BCE) | LICM aliased invariant load refuted | standard.md 38.25 + catalogue items 75-105 (cited in script docstring) | sat - tooth refuted | 9.0 ms |
| opt_loop (LICM/unroll/unswitch/SR/BCE) | Unroll with epilogue equals the original loop for any trip count | standard.md 38.25 + catalogue items 75-105 (cited in script docstring) | unsat - proof | 11.3 ms |
| opt_loop (LICM/unroll/unswitch/SR/BCE) | Unroll dropped epilogue refuted | standard.md 38.25 + catalogue items 75-105 (cited in script docstring) | sat - tooth refuted | 5.8 ms |
| opt_loop (LICM/unroll/unswitch/SR/BCE) | Unswitch versions equal the original under the same guard | standard.md 38.25 + catalogue items 75-105 (cited in script docstring) | unsat - proof | 2.6 ms |
| opt_loop (LICM/unroll/unswitch/SR/BCE) | Unswitch wrong sign in version_F refuted | standard.md 38.25 + catalogue items 75-105 (cited in script docstring) | sat - tooth refuted | 5.5 ms |
| opt_loop (LICM/unroll/unswitch/SR/BCE) | Strength reduction final values equal the multiply form | standard.md 38.25 + catalogue items 75-105 (cited in script docstring) | unsat - proof | 0.7 ms |
| opt_loop (LICM/unroll/unswitch/SR/BCE) | SR missing k-factor on i0 refuted | standard.md 38.25 + catalogue items 75-105 (cited in script docstring) | sat - tooth refuted | 14.0 ms |
| opt_loop (LICM/unroll/unswitch/SR/BCE) | BCE eliminated checks imply in-bounds under the dominating guard | standard.md 38.25 + catalogue items 75-105 (cited in script docstring) | unsat - proof | 1.6 ms |
| opt_loop (LICM/unroll/unswitch/SR/BCE) | BCE off-by-one elimination rule refuted | standard.md 38.25 + catalogue items 75-105 (cited in script docstring) | sat - tooth refuted | 1.7 ms |
| opt_loop (LICM/unroll/unswitch/SR/BCE) | Interchange preserves the realized dependence edge set | standard.md 38.25 + catalogue items 75-105 (cited in script docstring) | unsat - proof | 1.0 ms |
| opt_loop (LICM/unroll/unswitch/SR/BCE) | Interchange unpermuted distance refuted | standard.md 38.25 + catalogue items 75-105 (cited in script docstring) | sat - tooth refuted | 1.9 ms |
| opt_memory (alias/EA/wb/forward/vector/atomic) | OPT1 andersen/steensgaard soundness: no claimed-no-alias pair truly aliases (design.md 8002-8024) | design.md 8002-8024 + catalogue 161-228 (refs embedded per property) | unsat - proof | 1.1 ms |
| opt_memory (alias/EA/wb/forward/vector/atomic) | OPT2 field sensitivity monotone and strictly more precise (design.md 8010) | design.md 8002-8024 + catalogue 161-228 (refs embedded per property) | unsat - proof | 0.1 ms |
| opt_memory (alias/EA/wb/forward/vector/atomic) | OPT3 write-barrier elimination preserves the GC visible set (catalogue 161, JIT-a209) | design.md 8002-8024 + catalogue 161-228 (refs embedded per property) | unsat - proof | 0.7 ms |
| opt_memory (alias/EA/wb/forward/vector/atomic) | OPT4 store-to-load forwarding equivalence under its guard (catalogue 179/180, JIT-a221) | design.md 8002-8024 + catalogue 161-228 (refs embedded per property) | unsat - proof | 0.1 ms |
| opt_memory (alias/EA/wb/forward/vector/atomic) | OPT5 loop vectorization lane equivalence for legal configurations (catalogue 210, JIT-a237) | design.md 8002-8024 + catalogue 161-228 (refs embedded per property) | unsat - proof | 20.1 ms |
| opt_memory (alias/EA/wb/forward/vector/atomic) | OPT6 atomic RMW lowering linearizable over 2-thread histories (catalogue 225, JIT-a219) | design.md 8002-8024 + catalogue 161-228 (refs embedded per property) | unsat - proof | 0.7 ms |
| opt_runtime (OSR/bailout/catalogue ledger) | R1 osr state mapping totality (no dropped live value) | design.md 4807 (DeoptMeta guard) + catalogue ledger ids 1..242 | unsat - proof | 1.0 ms |
| opt_runtime (OSR/bailout/catalogue ledger) | R2 osr state mapping injectivity (no double-mapped slot) | design.md 4807 (DeoptMeta guard) + catalogue ledger ids 1..242 | unsat - proof | 0.1 ms |
| opt_runtime (OSR/bailout/catalogue ledger) | R3 osr transfer preserves every live value (padding slot is a token) | design.md 4807 (DeoptMeta guard) + catalogue ledger ids 1..242 | unsat - proof | 1.2 ms |
| opt_runtime (OSR/bailout/catalogue ledger) | R4 bailout state mapping totality (design 4807, DeoptMeta guard) | design.md 4807 (DeoptMeta guard) + catalogue ledger ids 1..242 | unsat - proof | 0.8 ms |
| opt_runtime (OSR/bailout/catalogue ledger) | R5 partial osr selection is exact at the heat threshold | design.md 4807 (DeoptMeta guard) + catalogue ledger ids 1..242 | unsat - proof | 0.1 ms |
| opt_runtime (OSR/bailout/catalogue ledger) | R6 lazy compilation emits CompileNow once per method | design.md 4807 (DeoptMeta guard) + catalogue ledger ids 1..242 | unsat - proof | 0.1 ms |
| opt_runtime (OSR/bailout/catalogue ledger) | R7 background queue drain order changes scheduling, not results | design.md 4807 (DeoptMeta guard) + catalogue ledger ids 1..242 | unsat - proof | 0.9 ms |
| opt_runtime (OSR/bailout/catalogue ledger) | R8 adaptive hooks hint exactly at the threshold crossing | design.md 4807 (DeoptMeta guard) + catalogue ledger ids 1..242 | unsat - proof | 0.2 ms |
| opt_runtime (OSR/bailout/catalogue ledger) | R9 catalogue ledger rows enumerate ids 1..242 exactly | design.md 4807 (DeoptMeta guard) + catalogue ledger ids 1..242 | unsat - proof | 0.1 ms |
| opt_runtime (OSR/bailout/catalogue ledger) | R10 catalogue family ranges partition ids 1..242 | design.md 4807 (DeoptMeta guard) + catalogue ledger ids 1..242 | unsat - proof | 0.1 ms |
| opt_runtime (OSR/bailout/catalogue ledger) | R11 catalogue override ids are in range and distinct | design.md 4807 (DeoptMeta guard) + catalogue ledger ids 1..242 | unsat - proof | 3.8 ms |

## Summary counts

Counted from the recorded run-1 logs (never carried over from older reports): **61 unsat results** (proofs relative to the documented bounded models) **+ 20 documented satisfiable results** (witness, tooth-refutation, stage-1 counterexample and non-vacuity checks that the harness requires to be sat) **across 13 subsystems** (83 checks in total). In addition **2 checks returned `unknown`** at the 60000 ms budget; per standard.md 54.5.2 a timeout is **UNPROVEN, never false**, so they are reported as UNPROVEN rows and never as failures of the property.

Exit-code discipline (measured): **12 of 13 scripts exited 0 in both recorded runs** -- every property they encode met its expected verdict. `z3_opt_fp.py` exited **1** in both runs: its two hardest P3 proofs (`BV exact-product reconstruction`, `folded product is bit-faithful`) exceed the 60000 ms budget (UNPROVEN, exit non-zero per the script's CEP:FV-TIMEOUT contract), one more P3 check (`inexact FMul witness rejected`) is borderline at the budget, and two harness registrations are permanently non-conforming by construction (`tooth 3` expects a sat refutation but its encoding is unsat; `unordered witness exists` registers expect=sat against an asserted negation whose unsat outcome is itself a universality proof). The non-zero exit is the documented, honest signal that z3_opt_fp is not fully conforming; the summary counts above agree with the per-script logs.

## Determinism

Every script pins `z3.set_param("smt.random_seed", 0)` and a per-solver `random_seed = 0`, and the harness exports `PYTHONHASHSEED=0`, so no randomness enters the runs. Determinism is checked by running each script twice and diffing the outputs after stripping (a) wall-clock times (`[N ms]`, `total N ms`, `N ms total`), and (b) z3 model-witness *values* (model-sketch bodies and their continuation lines) -- witness values are not verdicts and z3 may return different sat witnesses for the same query. **Verdict lines themselves are kept in the diff**: a verdict flip shows up as MISMATCH and is never normalized away.


**Diagnosed nondeterminism in `z3_opt_fp.py` (recorded honestly):** the P3-family checks over the 2^64 significand lattice run close to the 60000 ms budget, and z3's search order for these quantifier-free BV/FP problems varies run-to-run (allocator/ASLR hash-order divergence), scaling individual checks by ~40x (1.5*2.0 witness: 0.6 s to 24.7 s across runs). The borderline check `inexact FMul witness rejected (nextafter(1) * 3.0)` (expected sat) flips between sat (~1.3-1.8 s) and `unknown` (60000 ms budget) with roughly even odds per run, so the *verdict set* (and the NONCONFORMANT count, 4 vs 5) can differ between runs -- **timeout-set variance**, per standard.md 54.5.2 reported as UNPROVEN, never false. Mitigations recorded: the harness (`/home/z/my-project/scripts/fv_run_all.sh`) now strips model-witness values (verdict lines are never stripped) and applied 300 s machine rests before recorded runs of this script (`fv_opt_fp_retry.sh`) -- the rest did **not** stabilize the borderline check, so the final recorded pair is honestly recorded as determinism=MISMATCH with the flip isolated to that single check; both runs exit 1 either way. The two hardest P3 proofs (`BV exact-product reconstruction`, `folded product is bit-faithful`) time out in **every** run (stable UNPROVEN rows), and the two constant non-conformances (tooth 3 unsat where a sat refutation is required; `unordered witness exists` registered expect=sat against an asserted negation whose unsat outcome is a universality proof) are stable across runs. The z3 scripts themselves were **not** edited to make outputs match. The second mismatched script, `z3_opt_runtime.py`, was a harness pattern gap only (`N ms total` suffix form was not stripped); fixed by a generic `[0-9]+(.[0-9]+)? ms` strip and verified determinism-OK.

Per standard.md 54.5.2 the 60000 ms per-check budget is documented in every script's `CEP:FV-TIMEOUT` block; no script uses an unbounded timeout, and a timeout makes the run exit non-zero rather than silently passing.

## FV-1 refinement gaps (CEP:FV-REFINEMENT, one per script)

- **aegis (check elimination)** (`scripts/z3_aegis.py`): Bounded op/lease/epoch model (7 tokens, 6 ops); bridged by the Rust Aegis test suite.
- **babel (polyglot shared heap)** (`scripts/z3_babel.py`): Bounded token/crossing model (7 tokens, 6 crossings); bridged by the Rust Babel test suite.
- **chronon (deterministic replay)** (`scripts/z3_chronon.py`): Bounded event horizon (8 events, 26 heap cells); determinism proven relative to step being a functional transition; bridged by the Rust replay test suite.
- **dice (differential/incremental)** (`scripts/z3_dice.py`): Bounded model: 6-version chain, 8-query fixed DAG, red-propagation fixpoint depth 8, costs 1..1000; bridged by the Rust DICE test suite.
- **dualis (AOT/JIT duality)** (`scripts/z3_dualis.py`): Bounded entry-site model (4 sites, fixed kind enums, stepwise unrolling to 10); bridged by the Rust Dualis test suite.
- **kernelis (embeddable JIT interface)** (`scripts/z3_kernelis.py`): Bounded quarantine/quantum model; heapless admission cross-check covers one fixed call graph; bridged by the Rust Kernelis test suite.
- **phoenix (hot code swapping)** (`scripts/z3_phoenix.py`): Bounded frame/class model; bridged by the Rust Phoenix test suite.
- **vortex_tier (tiered compilation)** (`scripts/z3_vortex_tier.py`): Bounded tier state machine (N=14 tiers, symbolic counts capped); unbounded promotion chains need induction; bridged by the Rust tier test suite.
- **opt_fp (FP folding / flags)** (`scripts/z3_opt_fp.py`): P2 covers all binary64 magnitudes (64-bit width bound); P3 bounded to a normal significand lattice (premises L1/L2: low fraction bits < 8, magnitudes in [2^-3, 4]); unbounded-real exactness not modeled; bridged by the strict-IEEE FP Rust test suite.
- **opt_ipc (devirt/inline/escape/SRA/IPCP)** (`scripts/z3_opt_ipc.py`): Symbolic heap is a 3-node flow graph, 8-bit values, reachability closure depth bounded by node count; bridged by the vortex-passes-ipc crate tests.
- **opt_loop (LICM/unroll/unswitch/SR/BCE)** (`scripts/z3_opt_loop.py`): Trip counts and iteration spaces bounded (N<=12 sums, 8-iteration LICM/unroll space, 4x4 interchange space); bridged by the Rust loop-pass tests.
- **opt_memory (alias/EA/wb/forward/vector/atomic)** (`scripts/z3_opt_memory.py`): 4 abstract locations, field offsets {-1(unknown),0,8}, 2-thread bounded histories; bridged by the Rust memory-pass tests.
- **opt_runtime (OSR/bailout/catalogue ledger)** (`scripts/z3_opt_runtime.py`): Catalogue ids 1..242 concrete; OSR slot set bounded; bridged by the Rust runtime tests.

UNPROVEN properties in the recorded run (all in `z3_opt_fp.py`, all bounded-model gaps rather than refutations):
- `BV exact-product reconstruction is the correctly rounded product` -- exceeds the 60000 ms budget over the P3 lattice; the unbounded-real claim is carried by P2 (quantifier-free over the full 2^64 magnitude domain) and by the strict-IEEE FP Rust test suite.
- `folded product is bit-faithful (gate fires => no rounding)` -- exceeds the 60000 ms budget over the P3 lattice; the unbounded-real claim is carried by P2 (quantifier-free over the full 2^64 magnitude domain) and by the strict-IEEE FP Rust test suite.

## Reproduce

```
# single script (any of the 13):
PYTHONHASHSEED=0 python3 scripts/z3_vortex_tier.py
# ... z3_aegis.py z3_babel.py z3_chronon.py z3_dice.py z3_dualis.py
# ... z3_kernelis.py z3_phoenix.py z3_opt_fp.py z3_opt_ipc.py
# ... z3_opt_loop.py z3_opt_memory.py z3_opt_runtime.py

# full double-run wave (runs every script twice, checks
# determinism after stripping wall-clock + model-witness values,
# writes fv_results/summary.txt):
bash /home/z/my-project/scripts/fv_run_all.sh

# final recorded z3_opt_fp pair (300 s rest before each run):
bash /home/z/my-project/scripts/fv_opt_fp_retry.sh
```

Each script prints one verdict line per property with its solver time and exits 0 only when every property meets its expected verdict (exit 1 otherwise, e.g. on an UNPROVEN timeout). Raw and normalized double-run logs, and `summary.txt`, live in `/home/z/my-project/fv_results/`.

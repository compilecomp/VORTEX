<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# find_loops (JIT-a160)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/loop_analysis.rs`.

## Tier 1: Beginner

Implements `find_loops`.

Why it exists: Every loop-aware pass consumes a LoopInfo list; the shortest cycle keeps nested-loop and exit consumers out of the body.

If it fails: A StatePhi whose state-r consumers never return to it yields no loop for that class; the pass never fails.

## Tier 2: Silicon Reality

Cost: O(|N| + |E_state|) per class per phi.

Assumptions: State-r edges form the effect chain; the verifier guarantees cycles pass through StatePhis.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: A StatePhi whose state-r consumers never return to it yields no loop for that class; the pass never fails.

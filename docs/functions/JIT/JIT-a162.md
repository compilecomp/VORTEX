<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# hoist_invariant_calls (JIT-a162)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/loop_higher.rs`.

## Tier 1: Beginner

Implements `hoist_invariant_calls`.

Why it exists: Pure invariant calls re-execute every iteration for no effect; hoisting executes them once (catalogue 106).

If it fails: Calls failing any gate are left untouched and counted; the transform itself cannot fail.

## Tier 2: Silicon Reality

Cost: O(|body| * |N| * |E|) per loop from the consumer sweeps of the reachability gate.

Assumptions: Purity of a callee is supplied by the caller from the interprocedural summaries (no Throw, only Call effects, pure transitive callees); call results do not feed control-class nodes directly (a pre-existing verifier constraint).

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Calls failing any gate are left untouched and counted; the transform itself cannot fail.

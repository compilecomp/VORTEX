<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# partial_vector_plan (JIT-a165)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/loop_higher.rs`.

## Tier 1: Beginner

Implements `partial_vector_plan`.

Why it exists: Partial vectorization keeps the scalar tail instead of rejecting the loop (catalogue 112).

If it fails: The plan carries `legal: false` with the blocking reason; cannot fail.

## Tier 2: Silicon Reality

Cost: O(dependences).

Assumptions: Affine accesses and dependences from dependence_distances.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: The plan carries `legal: false` with the blocking reason; cannot fail.

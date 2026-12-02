<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# vti_types (JIT-a175)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural/devirt.rs`.

## Tier 1: Beginner

Implements `vti_types`.

Why it exists: VTI facts feed RTA-filtered devirtualization (catalogue 122).

If it fails: Non-nominal values carry no facts; cannot fail.

## Tier 2: Silicon Reality

Cost: O(rounds * |E|), rounds bounded by chain depth.

Assumptions: Allocation types name one class each; Phis merge unions.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Non-nominal values carry no facts; cannot fail.

<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# pgo_classify (JIT-a184)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural/summary.rs`.

## Tier 1: Beginner

Implements `pgo_classify`.

Why it exists: Hot/cold facts gate every cost-based decision downstream (catalogue 136).

If it fails: Functions without weights land in `cold` (conservative); cannot fail.

## Tier 2: Silicon Reality

Cost: O(profile).

Assumptions: hot_threshold > cold_threshold.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Functions without weights land in `cold` (conservative); cannot fail.

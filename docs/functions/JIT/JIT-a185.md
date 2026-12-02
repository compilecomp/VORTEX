<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# autofdo_aggregate (JIT-a185)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural/summary.rs`.

## Tier 1: Beginner

Implements `autofdo_aggregate`.

Why it exists: Sample profiles drive the same hot/cold facts as instrumented PGO without instrumentation (catalogue 137).

If it fails: Out-of-range samples are counted in `unmatched`.

## Tier 2: Silicon Reality

Cost: O(samples * ranges).

Assumptions: Ranges are disjoint and sorted by start address.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Out-of-range samples are counted in `unmatched`.

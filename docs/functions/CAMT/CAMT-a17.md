<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# affinity_weights (CAMT-a17)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-camt/src/dslo.rs`.

## Tier 1: Beginner

Implements `affinity_weights`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; out-of-range field ids are ignored

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: static-only mode still reorders by static co-access.
- Truncation: weights saturate at u64::MAX via saturating_add.
- Wrapping: saturating at u64::MAX by construction.
- Error codes: none.

<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# variant_for_reuse_distance (CAMT-a03)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-camt/src/hierarchy.rs`.

## Tier 1: Beginner

Implements `variant_for_reuse_distance`.

Why it exists: Documented in the function's CEP block.

If it fails: returns None when the cache table is absent

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; callers disable SPP variant selection.
- Truncation: none documented; reuse distances are u64.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none.

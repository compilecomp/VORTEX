<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# distance_plan (CAMT-a13)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-camt/src/spp.rs`.

## Tier 1: Beginner

Implements `distance_plan`.

Why it exists: Documented in the function's CEP block.

If it fails: returns None when the trip count is infeasible without a route

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: predication or the two-bucket versioning route applies when available.
- Truncation: bucket distances are u32 lanes; the short bucket is at least one lane.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none.

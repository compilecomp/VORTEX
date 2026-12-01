<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# prefetch_distance (CAMT-a12)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-camt/src/spp.rs`.

## Tier 1: Beginner

Implements `prefetch_distance`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; degenerate inputs clamp to the documented bounds

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: a zero initiation interval clamps to one cycle before the division.
- Truncation: the distance clamps to MAX_DISTANCE_LANES.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none.

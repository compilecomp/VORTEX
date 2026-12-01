<!-- GENERATED FILE
Generator: scripts/gen_z_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# tables_are_concrete_and_coverage_matches_classes (JIT-z15)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-opt/src/tmd.rs`.

## Tier 1: Beginner

Implements `tables_are_concrete_and_coverage_matches_classes`.

Why it exists: Documented in the function's CEP block.

If it fails: A failing assertion aborts the test binary.

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the function declares no failure points.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: none; the function declares no failure points.

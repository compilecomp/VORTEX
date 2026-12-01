<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# is_world_sealed (DUALIS-a03)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-dualis/src/ledger.rs`.

## Tier 1: Beginner

Implements `is_world_sealed`.

Why it exists: Documented in the function's CEP block.

If it fails: none; returns false for every non-qualifying entry

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; unsealing happens only through boot re-qualification.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; the test never fails.

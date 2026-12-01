<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# run_scenario (DICE-a39)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-dice/src/differential.rs`.

## Tier 1: Beginner

Implements `run_scenario`.

Why it exists: Documented in the function's CEP block.

If it fails: Returns the mismatch description when any of the fingerprint, the oracle, or the query digests disagree.

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: Returns the mismatch description when any of the fingerprint, the oracle, or the query digests disagree.

<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# rewire_identity_data (DICE-a19)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-dice/src/store.rs`.

## Tier 1: Beginner

Implements `rewire_identity_data`.

Why it exists: Documented in the function's CEP block.

If it fails: Cannot fail; unknown ids leave the store untouched.

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: none; the function declares no failure points.

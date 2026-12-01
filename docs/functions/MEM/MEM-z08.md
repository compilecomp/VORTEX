<!-- GENERATED FILE
Generator: scripts/gen_z_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# make_root32 (MEM-z08)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-runtime/src/caps_ext.rs`.

## Tier 1: Beginner

Implements `make_root32`.

Why it exists: Documented in the function's CEP block.

If it fails: CapError::InvalidToken when the gate is not Extended; base Gct allocation failures propagate.

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: mask32 low bits match the base permission vocabulary.

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; failures surface as the typed errors listed below, never silent fallbacks.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: CapError::InvalidToken.

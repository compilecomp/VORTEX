<!-- GENERATED FILE
Generator: scripts/gen_z_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# initial (IR-z01)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-ugb/src/redefine.rs`.

## Tier 1: Beginner

Implements `initial`.

Why it exists: Documented in the function's CEP block.

If it fails: RedefineError::InstructionCountMismatch is impossible here; the decode loop drives both counts.

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: The method code decodes cleanly (6.9 verifier ran).

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; failures surface as the typed errors listed below, never silent fallbacks.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: RedefineError::InstructionCountMismatch.

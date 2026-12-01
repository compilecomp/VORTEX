<!-- GENERATED FILE
Generator: scripts/gen_z_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# redefine_unit (IR-z02)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-ugb/src/redefine.rs`.

## Tier 1: Beginner

Implements `redefine_unit`.

Why it exists: Documented in the function's CEP block.

If it fails: Typed RedefineError on count mismatch, unknown preserved id, or duplicate preserved id; the old table is never mutated.

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: The redefined unit re-verifies (Valid_UGB 6.9) separately.

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; failures surface as the typed errors listed below, never silent fallbacks.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: RedefineError.

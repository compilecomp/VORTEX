<!-- GENERATED FILE
Generator: scripts/gen_z_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# append (MEM-z01)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-runtime/src/replay_gc.rs`.

## Tier 1: Beginner

Implements `append`.

Why it exists: Documented in the function's CEP block.

If it fails: ReplayError::UndoLogFull at the capacity bound.

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: The caller captured old_value before committing the store; slot offsets advance arbitrarily (deltas are computed against the previous recorded slot).

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; failures surface as the typed errors listed below, never silent fallbacks.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: ReplayError::UndoLogFull.

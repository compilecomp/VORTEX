<!-- GENERATED FILE
Generator: scripts/gen_z_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# rewind_to (MEM-z02)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-runtime/src/replay_gc.rs`.

## Tier 1: Beginner

Implements `rewind_to`.

Why it exists: Documented in the function's CEP block.

If it fails: ReplayError::InvalidMarker when the marker is ahead of the log; restore callback failures propagate.

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: The restore closure writes the old value back to the slot it was recorded from.

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; failures surface as the typed errors listed below, never silent fallbacks.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: ReplayError::InvalidMarker.

<!-- GENERATED FILE
Generator: scripts/gen_z_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# compile_with_checkpoints (JIT-z06)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-tier/src/controller.rs`.

## Tier 1: Beginner

Implements `compile_with_checkpoints`.

Why it exists: Documented in the function's CEP block.

If it fails: False for cancelled or quarantined compiles; the caller transitions the state machine and installs nothing.

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: The budget's tick counter starts at zero per request.

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the function declares no failure points.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: none; the function declares no failure points.

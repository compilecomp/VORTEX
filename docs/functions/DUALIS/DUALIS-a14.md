<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# retarget (DUALIS-a14)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-dualis/src/dispatch.rs`.

## Tier 1: Beginner

Implements `retarget`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses unknown slot indexes and returns the error

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the slot word is either swapped or untouched.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: DispatchError::NoSuchSlot.

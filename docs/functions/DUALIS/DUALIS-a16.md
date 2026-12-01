<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# install_image_function (DUALIS-a16)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-dualis/src/ta.rs`.

## Tier 1: Beginner

Implements `install_image_function`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses the install and returns the error; state stays consistent

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: a failed forcing install leaves the function out of the TA table.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: TaError::AlreadyInstalled, TaError::HookUnavailable.

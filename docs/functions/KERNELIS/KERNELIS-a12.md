<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# new (KERNELIS-a12)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/src/env.rs`.

## Tier 1: Beginner

Implements `new`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses the environment and returns the validation failure

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the environment exists only in a validated state.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: Status::ErrArgs via config validation.

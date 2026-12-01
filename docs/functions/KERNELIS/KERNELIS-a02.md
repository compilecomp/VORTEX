<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# validate (KERNELIS-a02)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/src/config.rs`.

## Tier 1: Beginner

Implements `validate`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses the config and returns ErrArgs; no environment is created

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; size-first validation accepts or refuses the whole config.
- Truncation: none documented; fields are u64/u32 widths.
- Wrapping: no wrapping arithmetic documented.
- Error codes: Status::ErrArgs for every invalid field row.

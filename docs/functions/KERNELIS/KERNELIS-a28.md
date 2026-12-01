<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# vortex_value_get_i64 (KERNELIS-a28)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/src/exec.rs`.

## Tier 1: Beginner

Implements `vortex_value_get_i64`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses dead leases and non-integer values with ErrLease or ErrArgs

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; immediates decode or refuse.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: Status::ErrLease, Status::ErrArgs.

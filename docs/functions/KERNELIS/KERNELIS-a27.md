<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# vortex_value_kind (KERNELIS-a27)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/src/exec.rs`.

## Tier 1: Beginner

Implements `vortex_value_kind`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses dead leases and the reserved-invalid word with ErrLease or ErrArgs

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the classification is total over the value word set.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: Status::ErrLease, Status::ErrArgs.

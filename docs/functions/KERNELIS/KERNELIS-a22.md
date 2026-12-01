<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# vortex_compile (KERNELIS-a22)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/src/exec.rs`.

## Tier 1: Beginner

Implements `vortex_compile`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses the unit with the typed failure; nothing is installed on failure

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: install-on-timeout is the documented opt-in after an expired session.
- Truncation: diagnostic messages truncate to the fixed 96-byte buffer.
- Wrapping: modeled byte-cost multiplication uses saturating arithmetic.
- Error codes: Status::ErrCapability, Status::ErrCompile, Status::ErrCancelled, Status::ErrTimeout.

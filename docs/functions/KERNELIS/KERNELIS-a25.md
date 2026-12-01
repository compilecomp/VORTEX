<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# guest_exception (KERNELIS-a25)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/src/exec.rs`.

## Tier 1: Beginner

Implements `guest_exception`.

Why it exists: Documented in the function's CEP block.

If it fails: draws from the preallocated pool; exhaustion converts to ErrAllocDenied

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the throw path is allocation-free and bounded.
- Truncation: the message truncates to the fixed record and diagnostic buffers.
- Wrapping: no wrapping arithmetic documented.
- Error codes: Status::ErrGuestExc, Status::ErrAllocDenied.

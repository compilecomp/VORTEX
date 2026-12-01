<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# vortex_execute (KERNELIS-a24)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/src/exec.rs`.

## Tier 1: Beginner

Implements `vortex_execute`.

Why it exists: Documented in the function's CEP block.

If it fails: maps every guest outcome to exactly one normative status; the environment survives

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: the deopt demotion retries once on the T0 interpreter.
- Truncation: diagnostic messages truncate to the fixed 96-byte buffer.
- Wrapping: epoch counters use wrapping arithmetic by design.
- Error codes: Status::ErrTrap, Status::ErrAllocDenied, Status::ErrArenaExhausted, Status::ErrOom, Status::ErrStackOverflow, Status::ErrInternal, Status::ErrCancelled, Status::ErrEnv, Status::ErrGuestExc.

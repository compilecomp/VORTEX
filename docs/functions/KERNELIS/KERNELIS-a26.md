<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# execute_backend (KERNELIS-a26)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/src/exec.rs`.

## Tier 1: Beginner

Implements `execute_backend`.

Why it exists: Documented in the function's CEP block.

If it fails: returns the trap plus the watermark; the caller owns the status mapping

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: T1 stencil-unsupported opcodes and deopt both demote to the T0 interpreter.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: the trap taxonomy as RtResult errors.

<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# compile_session (KERNELIS-a23)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/src/exec.rs`.

## Tier 1: Beginner

Implements `compile_session`.

Why it exists: Documented in the function's CEP block.

If it fails: returns the typed failure; no partial install survives a failure

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: the T0 fallback covers methods the T1 planner refuses.
- Truncation: diagnostic messages truncate to the fixed 96-byte buffer.
- Wrapping: modeled byte-cost multiplication uses saturating arithmetic.
- Error codes: Status::ErrCompile, Status::ErrCancelled, Status::ErrTimeout.

<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# gate (KERNELIS-a13)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/src/env.rs`.

## Tier 1: Beginner

Implements `gate`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses the call and returns ErrEnv on every rejection row

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; destroyed and cross-thread calls fail closed.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: Status::ErrEnv.

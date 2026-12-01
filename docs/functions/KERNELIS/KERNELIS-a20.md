<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# destroy (KERNELIS-a20)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/src/env.rs`.

## Tier 1: Beginner

Implements `destroy`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses active executes and returns ErrEnv; the environment survives

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; destroy joins the grace protocol before marking destroyed.
- Truncation: none documented.
- Wrapping: epoch counters use wrapping arithmetic by design.
- Error codes: Status::ErrEnv.

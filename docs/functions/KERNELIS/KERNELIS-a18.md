<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# check_lease (KERNELIS-a18)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/src/env.rs`.

## Tier 1: Beginner

Implements `check_lease`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses dead unpinned leases and returns ErrLease

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: pinned offsets and value immediates always pass.
- Truncation: none documented.
- Wrapping: epoch comparison uses the wrapping lease counters by design.
- Error codes: Status::ErrLease.

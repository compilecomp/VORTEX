<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# pin_value (KERNELIS-a19)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/src/env.rs`.

## Tier 1: Beginner

Implements `pin_value`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses dead leases and non-references with ErrLease or ErrArgs

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the pin is either registered or refused.
- Truncation: none documented.
- Wrapping: epoch comparison uses the wrapping lease counters by design.
- Error codes: Status::ErrLease, Status::ErrArgs.

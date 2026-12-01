<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# checkpoint (KERNELIS-a07)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/src/budget.rs`.

## Tier 1: Beginner

Implements `checkpoint`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; an expired checkpoint reports the deadline outcome

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: the session arbitration decides install or quarantine once, at the end.
- Truncation: none documented; modeled nanoseconds are u64.
- Wrapping: saturating arithmetic on spent-time accumulation.
- Error codes: none; the outcome is a CheckOutcome value.

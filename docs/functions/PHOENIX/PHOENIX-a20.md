<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# negative_certificate_mismatch_refuses_reentry (PHOENIX-a20)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-phoenix/tests/phoenix_negative.rs`.

## Tier 1: Beginner

Implements `negative_certificate_mismatch_refuses_reentry`.

Why it exists: Documented in the function's CEP block.

If it fails: a failed assert aborts the test binary

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none.
- Truncation: none.
- Wrapping: none.
- Error codes: none; failures are assertions.

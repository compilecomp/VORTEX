<!-- GENERATED FILE
Generator: scripts/gen_chronon_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# truncated_log_refused_by_session (CHRONON-a23)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-chronon/tests/chronon.rs`.

## Tier 1: Beginner

Implements `truncated_log_refused_by_session`.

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

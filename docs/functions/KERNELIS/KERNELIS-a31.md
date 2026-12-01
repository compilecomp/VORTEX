<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# unit_div_zero (KERNELIS-a31)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/tests/kernelis.rs`.

## Tier 1: Beginner

Implements `unit_div_zero`.

Why it exists: Documented in the function's CEP block.

If it fails: the asm expect aborts the test binary on a fixture syntax error

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none.
- Truncation: none.
- Wrapping: none.
- Error codes: none; failures are expectations.

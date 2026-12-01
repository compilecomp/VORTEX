<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# inv4_leases_die_at_next_execute_and_pins_survive (KERNELIS-a39)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/tests/kernelis.rs`.

## Tier 1: Beginner

Implements `inv4_leases_die_at_next_execute_and_pins_survive`.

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

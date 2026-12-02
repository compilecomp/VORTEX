<!-- GENERATED FILE
Generator: scripts/gen_pass_driver_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# osr_map_total_and_transfer_preserves_values (JIT-a254)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-driver/tests/driver.rs`.

## Tier 1: Beginner

Implements `osr_map_total_and_transfer_preserves_values`.

Why it exists: Documented in the function's CEP block.

If it fails: a failed assert aborts the test binary

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-passes-driver

## Silent Failure Checklist

- Fallbacks: none.
- Truncation: none.
- Wrapping: none.
- Error codes: none; failures are assertions.

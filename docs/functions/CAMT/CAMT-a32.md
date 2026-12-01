<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# neg_interior_mask_without_fault_suppress_refused (CAMT-a32)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-camt/tests/camt_negatives.rs`.

## Tier 1: Beginner

Implements `neg_interior_mask_without_fault_suppress_refused`.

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

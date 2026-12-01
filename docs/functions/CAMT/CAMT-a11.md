<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# stride_is_stable (CAMT-a11)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-camt/src/spp.rs`.

## Tier 1: Beginner

Implements `stride_is_stable`.

Why it exists: Documented in the function's CEP block.

If it fails: returns None for absent, unstable, or inconsistent input

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; insertion is disabled for that op.
- Truncation: probabilities are f64 over observation counts.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none.

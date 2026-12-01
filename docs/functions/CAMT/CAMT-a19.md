<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# split_hot_cold (CAMT-a19)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-camt/src/dslo.rs`.

## Tier 1: Beginner

Implements `split_hot_cold`.

Why it exists: Documented in the function's CEP block.

If it fails: returns None for empty or total hot sets

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; nothing splits.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none.

<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# apply_layout_transformation (CAMT-a22)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-camt/src/dslo.rs`.

## Tier 1: Beginner

Implements `apply_layout_transformation`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; counters saturate

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none.
- Truncation: the version and the transformation count saturate at their u32/u64 range.
- Wrapping: saturating arithmetic by construction.
- Error codes: none.

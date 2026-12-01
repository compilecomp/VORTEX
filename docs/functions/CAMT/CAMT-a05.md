<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# extract_shape (CAMT-a05)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-camt/src/shape.rs`.

## Tier 1: Beginner

Implements `extract_shape`.

Why it exists: Documented in the function's CEP block.

If it fails: returns Shape::Rejected with the documented reason; nothing is transformed

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the rejection rule is total over the input space.
- Truncation: none documented; element sizes come from the type lattice.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; rejection is a value, not an error.

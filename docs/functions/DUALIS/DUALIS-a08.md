<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# encode (DUALIS-a08)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-dualis/src/image.rs`.

## Tier 1: Beginner

Implements `encode`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; allocation growth is the only effect

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none.
- Truncation: counts narrow to u32 with as-casts over model sizes bounded by test fixtures; sizes are modeled values.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none.

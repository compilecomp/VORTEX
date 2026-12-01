<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# publish (PHOENIX-a09)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-phoenix/src/pipeline.rs`.

## Tier 1: Beginner

Implements `publish`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses when the table entry vanished; otherwise the flip cannot fail

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the flip is one atomic word store.
- Truncation: none documented; epochs are u32 inside the packed word.
- Wrapping: epoch increments use saturating_add at u32 range.
- Error codes: SwapError::UnknownFunction.

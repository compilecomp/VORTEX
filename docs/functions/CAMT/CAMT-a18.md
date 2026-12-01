<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# pack_lines (CAMT-a18)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-camt/src/dslo.rs`.

## Tier 1: Beginner

Implements `pack_lines`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; zero alignment inputs are clamped to one

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: ties resolve to the lowest field id, so the order is deterministic.
- Truncation: offsets and record size are u32 over model sizes.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none.

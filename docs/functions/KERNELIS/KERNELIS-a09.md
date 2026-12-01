<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# alloc (KERNELIS-a09)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/src/env.rs`.

## Tier 1: Beginner

Implements `alloc`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; the table hands out opaque generationed ids

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; a freed slot is reissued with a bumped generation.
- Truncation: none documented; ids pack a u16 slot index and a u16 generation.
- Wrapping: generation counters use wrapping arithmetic by design.
- Error codes: none; allocation never fails.

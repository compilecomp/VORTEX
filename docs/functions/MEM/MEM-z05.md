<!-- GENERATED FILE
Generator: scripts/gen_z_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# identity_token (MEM-z05)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-runtime/src/side_tables.rs`.

## Tier 1: Beginner

Implements `identity_token`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: Object offsets live in the arena; evacuation updates the address mapping through retarget.

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the function cannot fail.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: none; the function declares no failure points.

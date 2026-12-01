<!-- GENERATED FILE
Generator: scripts/gen_z_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# record_coaccess (JIT-z09)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-t1/src/profile_ext.rs`.

## Tier 1: Beginner

Implements `record_coaccess`.

Why it exists: Documented in the function's CEP block.

If it fails: No-op for equal offsets (a pair needs two fields).

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the function declares no failure points.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: none; the function declares no failure points.

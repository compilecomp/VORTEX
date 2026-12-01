<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# build_migration_map (PHOENIX-a03)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-phoenix/src/anchor.rs`.

## Tier 1: Beginner

Implements `build_migration_map`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses construction when a resumable anchor fails stub emission; the map is not built

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the map is complete or refused.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: MapError::Stub wrapping StubError.

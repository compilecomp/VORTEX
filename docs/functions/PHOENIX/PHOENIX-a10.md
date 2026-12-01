<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# at_safepoint (PHOENIX-a10)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-phoenix/src/pipeline.rs`.

## Tier 1: Beginner

Implements `at_safepoint`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; outcomes are defined per frame and reclamation follows the recount

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: unmapped functions are untouched; barrier frames defer; T0 is the universal fallback.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none.

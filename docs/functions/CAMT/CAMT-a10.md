<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# coalesce_indexed (CAMT-a10)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-camt/src/gsc.rs`.

## Tier 1: Beginner

Implements `coalesce_indexed`.

Why it exists: Documented in the function's CEP block.

If it fails: returns the retained recipe or Unchanged with a documented reason

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: reference elements keep per-element semantics; unmodeled compare-and-select keeps the gather.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none.

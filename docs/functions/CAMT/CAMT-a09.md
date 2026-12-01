<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# coalesce_affine (CAMT-a09)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-camt/src/gsc.rs`.

## Tier 1: Beginner

Implements `coalesce_affine`.

Why it exists: Documented in the function's CEP block.

If it fails: returns Unchanged with the matrix or ordering reason

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: stores run the scatter-ordering gate; unsafe reordering refuses with ReorderingUnsafe.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none.

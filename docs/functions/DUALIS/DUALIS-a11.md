<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# boot (DUALIS-a11)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-dualis/src/image.rs`.

## Tier 1: Beginner

Implements `boot`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; predicate failures surface in the boot report

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; failing predicates are fired, never silently kept.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; results are reported in BootReport.

<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# migrate_on_osr (DUALIS-a21)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-dualis/src/ta.rs`.

## Tier 1: Beginner

Implements `migrate_on_osr`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses targets below T2 and returns the error

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: TaError::TierNotStepwise.

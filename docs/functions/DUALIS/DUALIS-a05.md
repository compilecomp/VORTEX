<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# seal (DUALIS-a05)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-dualis/src/ledger.rs`.

## Tier 1: Beginner

Implements `seal`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses to seal and reports the error; the state is unchanged

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; an entry is sealed or left untouched.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: LedgerBuildError::ProfileBiasedSeal, LedgerBuildError::InvalidRange.

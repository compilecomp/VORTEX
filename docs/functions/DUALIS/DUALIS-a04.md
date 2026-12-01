<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# add (DUALIS-a04)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-dualis/src/ledger.rs`.

## Tier 1: Beginner

Implements `add`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses the assumption and returns the error; nothing is appended

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the entry is either added or refused.
- Truncation: none documented; ids are u32 counters.
- Wrapping: no wrapping arithmetic documented.
- Error codes: LedgerBuildError::UnregisteredAssumption, LedgerBuildError::InvalidRange.

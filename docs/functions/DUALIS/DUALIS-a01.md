<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# treatment (DUALIS-a01)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-dualis/src/ledger.rs`.

## Tier 1: Beginner

Implements `treatment`.

Why it exists: Documented in the function's CEP block.

If it fails: none; classification is total over the closed kind set

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; every kind maps to InlineGuard or LedgerEvent.
- Truncation: none documented; no integer narrowing occurs.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; classification never fails.

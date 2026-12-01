<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# soa_plan (CAMT-a21)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-camt/src/dslo.rs`.

## Tier 1: Beginner

Implements `soa_plan`.

Why it exists: Documented in the function's CEP block.

If it fails: returns the typed SoaRefusal; nothing is transformed

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; pinned layouts, raw pointers, a missing ledger assumption, and reference planes all refuse.
- Truncation: plane slots are enumerate indices.
- Wrapping: no wrapping arithmetic documented.
- Error codes: SoaRefusal::PinnedLayout, LiveInteriorRawPointer, LedgerAssumptionMissing, ReferenceElements, UnknownField.

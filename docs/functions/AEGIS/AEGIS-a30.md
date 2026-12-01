<!-- GENERATED FILE
Generator: scripts/gen_aegis_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# rederive_capability (AEGIS-a30)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-aegis/src/ledger.rs`.

## Tier 1: Beginner

Implements `rederive_capability`.

Why it exists: Documented in the function's CEP block.

If it fails: returns Err at the first broken capability condition

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-aegis

## Silent Failure Checklist

- Fallbacks: typed Err text for a missing no-attenuation, grant, admission, mask coverage, or extent failure.
- Truncation: none documented; extents are i64.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; failures are typed Err values.

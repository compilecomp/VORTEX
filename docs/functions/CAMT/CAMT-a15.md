<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# requalification_step (CAMT-a15)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-camt/src/spp.rs`.

## Tier 1: Beginner

Implements `requalification_step`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; the guard state is monotone in trips

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: a disproved stride deactivates the family and routes it to the deopt event.
- Truncation: the trip counter saturates at u64 range by monotone increment.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none.

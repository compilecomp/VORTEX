<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# check_grants (KERNELIS-a04)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/src/caps.rs`.

## Tier 1: Beginner

Implements `check_grants`.

Why it exists: Documented in the function's CEP block.

If it fails: none; returns the missing bit set, empty when granted

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; extension bits count as granted only when the feature gate is set.
- Truncation: none documented.
- Wrapping: bitwise and/not over the 32-bit permission space.
- Error codes: none; the check never fails.

<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# required_mask (KERNELIS-a03)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/src/caps.rs`.

## Tier 1: Beginner

Implements `required_mask`.

Why it exists: Documented in the function's CEP block.

If it fails: none; the scan is total over declared env caps and FFI caps

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; undeclared requirements simply contribute no bits.
- Truncation: none documented.
- Wrapping: bitwise or over the 32-bit permission space.
- Error codes: none; the scan never fails.

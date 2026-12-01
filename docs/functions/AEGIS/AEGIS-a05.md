<!-- GENERATED FILE
Generator: scripts/gen_aegis_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# no_attenuation_violation (AEGIS-a05)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-aegis/src/lease.rs`.

## Tier 1: Beginner

Implements `no_attenuation_violation`.

Why it exists: Documented in the function's CEP block.

If it fails: returns true (violated); capability proofs must not apply

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-aegis

## Silent Failure Checklist

- Fallbacks: none.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; the verdict is boolean.

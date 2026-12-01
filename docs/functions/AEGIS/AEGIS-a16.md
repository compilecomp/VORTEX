<!-- GENERATED FILE
Generator: scripts/gen_aegis_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# verify_guard_barriers (AEGIS-a16)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-aegis/src/guards.rs`.

## Tier 1: Beginner

Implements `verify_guard_barriers`.

Why it exists: Documented in the function's CEP block.

If it fails: returns Err with the first violation in guard-id order

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-aegis

## Silent Failure Checklist

- Fallbacks: none.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; violations are typed BarrierViolation values.

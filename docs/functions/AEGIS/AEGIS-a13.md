<!-- GENERATED FILE
Generator: scripts/gen_aegis_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# state_reaches (AEGIS-a13)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-aegis/src/guards.rs`.

## Tier 1: Beginner

Implements `state_reaches`.

Why it exists: Documented in the function's CEP block.

If it fails: returns false when the chain does not reach the ancestor

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-aegis

## Silent Failure Checklist

- Fallbacks: none.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; the verdict is boolean.

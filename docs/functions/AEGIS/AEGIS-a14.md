<!-- GENERATED FILE
Generator: scripts/gen_aegis_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# insert_guard (AEGIS-a14)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-aegis/src/guards.rs`.

## Tier 1: Beginner

Implements `insert_guard`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; the rewired graph verifies after the call

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-aegis

## Silent Failure Checklist

- Fallbacks: the chain producer defaults to NodeId(0) when the site has no state edge on the region.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none.

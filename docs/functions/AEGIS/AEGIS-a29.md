<!-- GENERATED FILE
Generator: scripts/gen_aegis_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# apply_speculative (AEGIS-a29)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-aegis/src/eliminate.rs`.

## Tier 1: Beginner

Implements `apply_speculative`.

Why it exists: Documented in the function's CEP block.

If it fails: returns None on fusion containment failure; the member stays checked

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-aegis

## Silent Failure Checklist

- Fallbacks: a refused fusion keeps the site's annotation; insertion places a barrier-flagged guard at the chain position.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; the plan resolves to Some or None.

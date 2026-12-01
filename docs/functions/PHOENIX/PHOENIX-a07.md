<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# compose_decision (PHOENIX-a07)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-phoenix/src/anchor.rs`.

## Tier 1: Beginner

Implements `compose_decision`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; untranslated anchors yield NoMappedAnchor

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: a T0 decision in the first map stays T0; certified decisions continue through the second map.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none.

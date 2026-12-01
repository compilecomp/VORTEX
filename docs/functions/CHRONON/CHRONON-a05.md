<!-- GENERATED FILE
Generator: scripts/gen_chronon_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# finish (CHRONON-a05)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-chronon/src/log.rs`.

## Tier 1: Beginner

Implements `finish`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; the marking is a state update

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the failure decision comes from the recorder.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none.

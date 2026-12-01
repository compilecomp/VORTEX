<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# exit_execute (KERNELIS-a15)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/src/env.rs`.

## Tier 1: Beginner

Implements `exit_execute`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; unmatched exits saturate at zero

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none.
- Truncation: none documented.
- Wrapping: depth and epoch counters saturate or wrap by documented design.
- Error codes: none.

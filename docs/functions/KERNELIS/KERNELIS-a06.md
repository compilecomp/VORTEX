<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# check_heapless (KERNELIS-a06)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/src/allocfx.rs`.

## Tier 1: Beginner

Implements `check_heapless`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses the unit and returns the typed compile error with the site offset

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: the runtime-deny escape hatch admits approved units with sites.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: Status::ErrCompile with the offending site offset.

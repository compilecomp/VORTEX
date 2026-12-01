<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# collect_grace (KERNELIS-a17)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/src/env.rs`.

## Tier 1: Beginner

Implements `collect_grace`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; entries are reclaimed only after two quiet epochs

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; unexpired entries stay resident until their grace lapses.
- Truncation: none documented.
- Wrapping: epoch comparison uses the wrapping q_E counter by design.
- Error codes: none.

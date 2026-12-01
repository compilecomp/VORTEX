<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# coalesce (CAMT-a08)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-camt/src/gsc.rs`.

## Tier 1: Beginner

Implements `coalesce`.

Why it exists: Documented in the function's CEP block.

If it fails: returns Unchanged with a documented refusal reason

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: the original access pattern is kept on any missing fact.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; degradation is a typed recipe.

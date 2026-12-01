<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# decide (PHOENIX-a04)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-phoenix/src/anchor.rs`.

## Tier 1: Beginner

Implements `decide`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; every unmatched state yields a defined T0 reason

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: certified re-entry or T0 materialization; there is no fourth outcome.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; the decision is total (invariant 1).

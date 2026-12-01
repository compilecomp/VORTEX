<!-- GENERATED FILE
Generator: scripts/gen_chronon_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# differential_check (CHRONON-a17)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-chronon/src/replay.rs`.

## Tier 1: Beginner

Implements `differential_check`.

Why it exists: Documented in the function's CEP block.

If it fails: reports the first differing decision loudly

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; mismatches are never silently trusted.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: ReplayError::DecisionMismatch.

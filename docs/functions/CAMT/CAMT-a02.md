<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# iteration_headroom_bytes (CAMT-a02)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-camt/src/hierarchy.rs`.

## Tier 1: Beginner

Implements `iteration_headroom_bytes`.

Why it exists: Documented in the function's CEP block.

If it fails: returns None for a zero initiation interval

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: the GC-activity guard halves the budget while evacuation is active; without the signal the budget runs unguarded.
- Truncation: the result floors to u64; model inputs are bounded.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; None is the documented missing-entry outcome.

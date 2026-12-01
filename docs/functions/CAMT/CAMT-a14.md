<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# plan_prefetches (CAMT-a14)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-camt/src/spp.rs`.

## Tier 1: Beginner

Implements `plan_prefetches`.

Why it exists: Documented in the function's CEP block.

If it fails: records a documented SppSkipReason per disabled op; never fails

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: a missing Memory Hierarchy table disables insertion for every op of the loop.
- Truncation: the per-iteration budget subtracts saturated model bytes.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; skips are values, not errors.

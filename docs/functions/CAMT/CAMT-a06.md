<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# widening_legality (CAMT-a06)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-camt/src/gsc.rs`.

## Tier 1: Beginner

Implements `widening_legality`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses with WideningRefusal; an unproven range is never emitted

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; trailing masks widen the proved prefix and blend the tail.
- Truncation: lane counts are u32 over model spans.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; refusal is a typed value.

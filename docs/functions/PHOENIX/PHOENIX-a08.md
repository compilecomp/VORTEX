<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# request_swap (PHOENIX-a08)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-phoenix/src/pipeline.rs`.

## Tier 1: Beginner

Implements `request_swap`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses unknown functions, in-flight swaps, undrained residency, invalid units, static-validation failures, and map failures; every failure aborts before visible state changes

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the gate releases on abort.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: SwapError::UnknownFunction, SwapInFlight, DrainPending, InvalidUnit, StaticValidation, Map.

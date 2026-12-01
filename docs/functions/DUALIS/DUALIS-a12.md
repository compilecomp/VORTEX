<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# on_dynamic_event (DUALIS-a12)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-dualis/src/image.rs`.

## Tier 1: Beginner

Implements `on_dynamic_event`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; every trigger maps to a defined decision

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: ContinueInTaMode is the documented stripped-JIT fallback (T0 execution).
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; closed-world attempts yield the catchable RefusedInClosedWorld decision.

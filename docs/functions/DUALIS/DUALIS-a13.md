<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# plan_dispatch_sites (DUALIS-a13)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-dualis/src/dispatch.rs`.

## Tier 1: Beginner

Implements `plan_dispatch_sites`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses to produce a partial plan and returns the error

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the plan is complete or refused.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: DispatchError::NoSlotForTarget.

<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# on_guard_failure (DUALIS-a18)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-dualis/src/ta.rs`.

## Tier 1: Beginner

Implements `on_guard_failure`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses unknown methods; demotion goes through the forcing hook

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the demotion lands at logical tier T0.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: TaError::UnknownFunction, TaError::HookUnavailable.

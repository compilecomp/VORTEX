<!-- GENERATED FILE
Generator: scripts/gen_z_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# force_promote (JIT-z01)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-tier/src/forcing.rs`.

## Tier 1: Beginner

Implements `force_promote`.

Why it exists: Documented in the function's CEP block.

If it fails: ForcingError::NotStepwise for unsealed skips; ForcingError::UnknownFunction for untracked methods.

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: The caller serializes concurrent forces per method.

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; failures surface as the typed errors listed below, never silent fallbacks.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: ForcingError::NotStepwise, ForcingError::UnknownFunction.

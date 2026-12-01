<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# effective_profile_weight_pm (DUALIS-a19)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-dualis/src/ta.rs`.

## Tier 1: Beginner

Implements `effective_profile_weight_pm`.

Why it exists: Documented in the function's CEP block.

If it fails: returns None for functions without an injected profile

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none.
- Truncation: per-mille weights are u64 with saturating multiply and divide.
- Wrapping: saturating arithmetic by construction.
- Error codes: none.

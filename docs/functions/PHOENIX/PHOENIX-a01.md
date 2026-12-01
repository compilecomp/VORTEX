<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# plan_transfers (PHOENIX-a01)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-phoenix/src/stub.rs`.

## Tier 1: Beginner

Implements `plan_transfers`.

Why it exists: Documented in the function's CEP block.

If it fails: a missing source variable or unbound slot refuses with the certificate failure; nothing is mapped

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the plan is resolved or refused.
- Truncation: none documented; slot ids are u32.
- Wrapping: no wrapping arithmetic documented.
- Error codes: T0Reason::CertificateFailed.

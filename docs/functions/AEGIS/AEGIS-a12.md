<!-- GENERATED FILE
Generator: scripts/gen_aegis_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# plan_speculative (AEGIS-a12)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-aegis/src/solve.rs`.

## Tier 1: Beginner

Implements `plan_speculative`.

Why it exists: Documented in the function's CEP block.

If it fails: returns None when profile, hygiene, or scope fails

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-aegis

## Silent Failure Checklist

- Fallbacks: the caller retains the check.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; the plan is Some or None.

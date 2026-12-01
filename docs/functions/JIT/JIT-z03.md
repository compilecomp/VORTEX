<!-- GENERATED FILE
Generator: scripts/gen_z_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# new (JIT-z03)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-tier/src/budget.rs`.

## Tier 1: Beginner

Implements `new`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: budget_ticks and expected_checkpoints are nonzero.

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the function cannot fail.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: none; the function declares no failure points.

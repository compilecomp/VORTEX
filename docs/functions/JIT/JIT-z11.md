<!-- GENERATED FILE
Generator: scripts/gen_z_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# prefetch_budget_bytes_per_cycle (JIT-z11)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-opt/src/tmd.rs`.

## Tier 1: Beginner

Implements `prefetch_budget_bytes_per_cycle`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the function cannot fail.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: none; the function declares no failure points.

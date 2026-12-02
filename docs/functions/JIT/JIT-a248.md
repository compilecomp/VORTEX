<!-- GENERATED FILE
Generator: scripts/gen_pass_driver_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# ic_step (JIT-a248)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-driver/src/runtime_mech.rs`.

## Tier 1: Beginner

Implements `ic_step`.

Why it exists: Documented in the function's CEP block.

If it fails: Cannot fail; every state and key combination yields a defined action (totality is asserted by tests and the z3 proof for the mapping it consumes).

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-passes-driver

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: none; the function declares no failure points.

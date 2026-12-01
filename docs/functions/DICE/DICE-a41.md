<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# apply_redefinition (DICE-a41)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-dice/src/lib.rs`.

## Tier 1: Beginner

Implements `apply_redefinition`.

Why it exists: Documented in the function's CEP block.

If it fails: Total kills, gate refusals, and cap violations return the FullRecompile route; re-spine mismatches and poisoning surface as typed errors and the persisted chain is untouched.

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: Total kills, gate refusals, and cap violations return the FullRecompile route; re-spine mismatches and poisoning surface as typed errors and the persisted chain is untouched.

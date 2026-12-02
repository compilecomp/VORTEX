<!-- GENERATED FILE
Generator: scripts/gen_cs_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# dice_derived_diff (CS-a29)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-cli/src/subsystems/phoenix.rs`.

## Tier 1: Beginner

Implements `dice_derived_diff`.

Why it exists: Documented in the function's CEP block.

If it fails: Returns Err when the DICE persist or reparse is refused,

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo run -p vortex-cli -- subsystems

## Silent Failure Checklist

- Fallbacks: none; failures surface as typed errors or documented exit codes.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: none; the driver maps typed failures to exit codes 1 and 2.

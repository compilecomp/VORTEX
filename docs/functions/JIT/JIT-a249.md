<!-- GENERATED FILE
Generator: scripts/gen_pass_driver_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# check_bailout_totality (JIT-a249)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-driver/src/osr.rs`.

## Tier 1: Beginner

Implements `check_bailout_totality`.

Why it exists: Documented in the function's CEP block.

If it fails: Returns BailoutError::Unmapped for a missing live value, SlotReuse for two live values on one slot, Duplicated for a repeated live value, and LocalOutOfRange for a bad index.

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-passes-driver

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: Returns BailoutError::Unmapped for a missing live value, SlotReuse for two live values on one slot, Duplicated for a repeated live value, and LocalOutOfRange for a bad index.

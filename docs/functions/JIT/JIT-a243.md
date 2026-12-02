<!-- GENERATED FILE
Generator: scripts/gen_pass_driver_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# build_osr_map (JIT-a243)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-driver/src/osr.rs`.

## Tier 1: Beginner

Implements `build_osr_map`.

Why it exists: Documented in the function's CEP block.

If it fails: Returns MappingError::Unmapped for a dropped live value, Duplicated for a double-mapped live value, SlotReuse for two live values on one slot, and the OutOfRange variants for bad indices.

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-passes-driver

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: Returns MappingError::Unmapped for a dropped live value, Duplicated for a double-mapped live value, SlotReuse for two live values on one slot, and the OutOfRange variants for bad indices.

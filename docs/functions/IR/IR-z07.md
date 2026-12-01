<!-- GENERATED FILE
Generator: scripts/gen_z_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# assign (IR-z07)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-ir/src/alias.rs`.

## Tier 1: Beginner

Implements `assign`.

Why it exists: Documented in the function's CEP block.

If it fails: AliasError::RegionOutOfRange for footprints beyond the graph's region classes; the epoch does not bump on a rejected Assign.

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: Region classes are numbered below 64.

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; failures surface as the typed errors listed below, never silent fallbacks.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: AliasError::RegionOutOfRange.

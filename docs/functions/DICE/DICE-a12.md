<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# prune (DICE-a12)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-dice/src/version.rs`.

## Tier 1: Beginner

Implements `prune`.

Why it exists: Documented in the function's CEP block.

If it fails: A candidate with live readers is refused with PruneBlocked: a pruned version has no live reader.

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: A candidate with live readers is refused with PruneBlocked: a pruned version has no live reader.

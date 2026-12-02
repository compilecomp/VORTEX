<!-- GENERATED FILE
Generator: scripts/gen_pass_driver_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# catalogue (JIT-a241)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-driver/src/catalogue.rs`.

## Tier 1: Beginner

Implements `catalogue`.

Why it exists: Documented in the function's CEP block.

If it fails: Panics on id gaps, duplicates, name mismatches against the generated table, or an override outside 1..=242 (invariant break).

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-passes-driver

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: Panics on id gaps, duplicates, name mismatches against the generated table, or an override outside 1..=242 (invariant break).

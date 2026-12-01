<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# on_event (DUALIS-a06)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-dualis/src/ledger.rs`.

## Tier 1: Beginner

Implements `on_event`.

Why it exists: Documented in the function's CEP block.

If it fails: yields LedgerEffect::None; no entry is mutated without dependents

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; a fired entry keeps its Fired state until recompilation.
- Truncation: none documented; ids are u32.
- Wrapping: epoch counters saturate at u64::MAX via saturating_add.
- Error codes: none; unknown events yield LedgerEffect::None.

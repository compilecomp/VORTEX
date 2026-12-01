<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# migrate_frames (PHOENIX-a05)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-phoenix/src/migrate.rs`.

## Tier 1: Beginner

Implements `migrate_frames`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; every frame receives a defined outcome and refusals are recorded

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: barrier frames defer; predicate failures keep natural-exit residency; both are recorded.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; outcomes are defined per frame (invariants 3 and 5).

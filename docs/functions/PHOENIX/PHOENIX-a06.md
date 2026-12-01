<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# recount (PHOENIX-a06)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-phoenix/src/residency.rs`.

## Tier 1: Beginner

Implements `recount`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; residency is recounted from the full snapshot

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the record is replaced with the recount result.
- Truncation: none documented; counts are u64.
- Wrapping: counts add over the snapshot; inputs are bounded by live frames.
- Error codes: none.

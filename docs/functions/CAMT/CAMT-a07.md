<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# scatter_ordering_legality (CAMT-a07)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-camt/src/gsc.rs`.

## Tier 1: Beginner

Implements `scatter_ordering_legality`.

Why it exists: Documented in the function's CEP block.

If it fails: returns OrderingLegality::Unsafe; the caller keeps the uncoalesced scatter

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: the versioned-guard route is returned when versioning is available.
- Truncation: footprint masks are u64 bit sets.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none.

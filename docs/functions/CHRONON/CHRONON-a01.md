<!-- GENERATED FILE
Generator: scripts/gen_chronon_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# encode_event (CHRONON-a01)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-chronon/src/event_codec.rs`.

## Tier 1: Beginner

Implements `encode_event`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; the output buffer grows as needed

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none.
- Truncation: none documented; u32 fields narrow with as-casts over modeled ids.
- Wrapping: seq deltas assume non-decreasing sequences; no wrapping arithmetic documented.
- Error codes: none; encoding cannot fail.

<!-- GENERATED FILE
Generator: scripts/gen_chronon_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# decode_kind (CHRONON-a26)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-chronon/src/event_codec.rs`.

## Tier 1: Beginner

Implements `decode_kind`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses the tag with DecodeError::UnknownKind; payload failures return the typed error

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; an unknown tag is loud version drift.
- Truncation: none documented; payload reads reject truncated input.
- Wrapping: none documented; fields narrow with as-casts over modeled ids.
- Error codes: DecodeError::UnknownKind, DecodeError::UnexpectedEnd, DecodeError::VarintOverflow, DecodeError::BadClockDomain.

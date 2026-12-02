<!-- GENERATED FILE
Generator: scripts/gen_chronon_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# decode_event (CHRONON-a02)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-chronon/src/event_codec.rs`.

## Tier 1: Beginner

Implements `decode_event`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses the input and returns the typed error; nothing is produced

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; truncated payloads and unknown tags are loud.
- Truncation: none documented; varints reject overflow.
- Wrapping: seq resolution adds the delta to prev_seq; no wrapping documented.
- Error codes: DecodeError::UnexpectedEnd, DecodeError::VarintOverflow, DecodeError::UnknownKind, DecodeError::BadClockDomain.

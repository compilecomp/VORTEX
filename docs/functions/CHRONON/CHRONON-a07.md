<!-- GENERATED FILE
Generator: scripts/gen_chronon_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# events (CHRONON-a07)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-chronon/src/log.rs`.

## Tier 1: Beginner

Implements `events`.

Why it exists: Documented in the function's CEP block.

If it fails: propagates LogError for checksum and payload failures

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; only the valid sealed prefix decodes under a truncated marker.
- Truncation: none documented.
- Wrapping: sequence chains add deltas; no wrapping documented.
- Error codes: LogError (including LogError::Event of every DecodeError variant).

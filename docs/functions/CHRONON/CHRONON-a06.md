<!-- GENERATED FILE
Generator: scripts/gen_chronon_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# from_bytes (CHRONON-a06)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-chronon/src/log_block.rs`.

## Tier 1: Beginner

Implements `from_bytes`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses the byte stream and returns the typed error; nothing is loaded

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; a corrupt container is never partially loaded.
- Truncation: none documented; fields are read as varints.
- Wrapping: no wrapping arithmetic documented.
- Error codes: LogError::BadMagic, LogError::BadVersion, LogError::BadWorldMode, LogError::BadReplayability, LogError::UnexpectedEnd, LogError::CorruptBlock, LogError::Event.

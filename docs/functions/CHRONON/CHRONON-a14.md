<!-- GENERATED FILE
Generator: scripts/gen_chronon_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# new (CHRONON-a14)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-chronon/src/replay.rs`.

## Tier 1: Beginner

Implements `new`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses to construct the session and returns the error

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; a refused log is never partially opened.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: ReplayError::NotReplayable, ReplayError::HeaderMismatch, ReplayError::WorldModeMismatch, ReplayError::Log.

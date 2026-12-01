<!-- GENERATED FILE
Generator: scripts/gen_chronon_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# run_forward (CHRONON-a15)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-chronon/src/replay.rs`.

## Tier 1: Beginner

Implements `run_forward`.

Why it exists: Documented in the function's CEP block.

If it fails: stops the replay and returns the typed error

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; underruns and missing grants are loud.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: ReplayError::NotReplayable, ReplayError::Machine (all MachineError variants).

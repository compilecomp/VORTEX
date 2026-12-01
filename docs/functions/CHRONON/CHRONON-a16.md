<!-- GENERATED FILE
Generator: scripts/gen_chronon_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# step_backward (CHRONON-a16)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-chronon/src/replay.rs`.

## Tier 1: Beginner

Implements `step_backward`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses targets without snapshot cover or below the undo baseline

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the backward granularity contract is enforced.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: ReplayError::NoSnapshotBefore, ReplayError::BelowSnapshotBaseline, ReplayError::Machine.

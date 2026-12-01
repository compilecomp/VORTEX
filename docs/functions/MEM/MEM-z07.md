<!-- GENERATED FILE
Generator: scripts/gen_z_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# acquire_exclusive (MEM-z07)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-runtime/src/monitor.rs`.

## Tier 1: Beginner

Implements `acquire_exclusive`.

Why it exists: Documented in the function's CEP block.

If it fails: MonitorError::WouldBlock while shared holds exist; MonitorError::Frozen on frozen descriptors.

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: Deterministic model: no parking, immediate verdict.

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; failures surface as the typed errors listed below, never silent fallbacks.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: MonitorError::WouldBlock, MonitorError::Frozen.

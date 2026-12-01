<!-- GENERATED FILE
Generator: scripts/gen_chronon_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# step (CHRONON-a25)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-chronon/src/machine.rs`.

## Tier 1: Beginner

Implements `step`.

Why it exists: Documented in the function's CEP block.

If it fails: returns the typed machine error; recorder failure is never an error

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; an empty grant queue in replay is a loud divergence.
- Truncation: none documented; env words narrow through the 8-byte little-endian fold.
- Wrapping: no wrapping arithmetic documented.
- Error codes: MachineError::Heap, MachineError::Unseen, MachineError::MissingHost, MachineError::NoGrantRecorded, MachineError::InvalidValue, MachineError::OutOfWords.

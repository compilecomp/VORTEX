<!-- GENERATED FILE
Generator: scripts/gen_chronon_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# record_run (CHRONON-a18)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-chronon/src/lib.rs`.

## Tier 1: Beginner

Implements `record_run`.

Why it exists: Documented in the function's CEP block.

If it fails: propagates machine failures; recorder failure only marks the log

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the recorder is present by construction in record mode.
- Truncation: none documented.
- Wrapping: step counts are usize; no wrapping arithmetic documented.
- Error codes: MachineError (all variants); documented invariant panic for the recorder consumption.

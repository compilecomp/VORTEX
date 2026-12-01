<!-- GENERATED FILE
Generator: scripts/gen_chronon_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# append_event (CHRONON-a04)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-chronon/src/log.rs`.

## Tier 1: Beginner

Implements `append_event`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; encoding and staging grow buffers as needed

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none.
- Truncation: none documented; sequence deltas are exact per thread.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none.

<!-- GENERATED FILE
Generator: scripts/gen_aegis_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# record_failure (AEGIS-a17)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-aegis/src/guards.rs`.

## Tier 1: Beginner

Implements `record_failure`.

Why it exists: Documented in the function's CEP block.

If it fails: returns false for unknown guard ids

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-aegis

## Silent Failure Checklist

- Fallbacks: none.
- Truncation: none documented; failure counters are u64.
- Wrapping: counter addition follows u64 overflow panics in debug and wrapping in release; the model keeps inputs bounded.
- Error codes: none; the verdict is boolean.

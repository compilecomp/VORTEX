<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# run_camt (CAMT-a23)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-camt/src/lib.rs`.

## Tier 1: Beginner

Implements `run_camt`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; every refusal is a typed per-op outcome

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: a disabled pass leaves its inputs untouched; missing proofs and footprints default to none and zero.
- Truncation: none documented; counters are usize over the input lengths.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; degradation is reported in CamtStats.

<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# draw (KERNELIS-a11)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/src/env.rs`.

## Tier 1: Beginner

Implements `draw`.

Why it exists: Documented in the function's CEP block.

If it fails: returns None when the preallocated pool is exhausted

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the caller converts exhaustion to the documented status.
- Truncation: the message truncates to the fixed record buffer.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; exhaustion is a None, not an error.

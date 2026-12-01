<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# map_trap (KERNELIS-a01)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/src/status.rs`.

## Tier 1: Beginner

Implements `map_trap`.

Why it exists: Documented in the function's CEP block.

If it fails: none; the mapping is total over the closed trap set and mode table

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; every trap maps to exactly one normative status row.
- Truncation: diagnostic messages truncate to the fixed 96-byte buffer.
- Wrapping: none; offsets and watermarks are passed through as u64.
- Error codes: none; the mapping never fails.

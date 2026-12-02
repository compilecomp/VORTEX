<!-- GENERATED FILE
Generator: scripts/gen_chronon_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# to_bytes (CHRONON-a27)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-chronon/src/log_block.rs`.

## Tier 1: Beginner

Implements `to_bytes`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; the output buffer grows as needed

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; open blocks are sealed first so the byte form ends at a valid boundary.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; serialization cannot fail.

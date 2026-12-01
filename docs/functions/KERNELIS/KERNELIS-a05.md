<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# scan_unit (KERNELIS-a05)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/src/allocfx.rs`.

## Tier 1: Beginner

Implements `scan_unit`.

Why it exists: Documented in the function's CEP block.

If it fails: none; classification is total over the opcode set and call edges

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; undeclared effects default to may_alloc per the CEP block.
- Truncation: none documented; site offsets are u32 instruction positions.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; the scan never fails.

<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# apply_relocations (DUALIS-a10)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-dualis/src/image.rs`.

## Tier 1: Beginner

Implements `apply_relocations`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses the write and returns the error; the state is unchanged

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; relocation is all-or-nothing per call validation.
- Truncation: offsets are u32 against a u64 section size.
- Wrapping: no wrapping arithmetic documented.
- Error codes: ImageDecodeError::BadEncoding after re-protection, ImageDecodeError::Truncated for out-of-range offsets.

<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# decode (DUALIS-a09)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-dualis/src/image.rs`.

## Tier 1: Beginner

Implements `decode`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses the byte stream and returns the typed error

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; a corrupt image is never partially loaded.
- Truncation: none documented; fields are read at fixed widths.
- Wrapping: no wrapping arithmetic documented.
- Error codes: ImageDecodeError::BadMagic, BadVersion, Truncated, TrailingBytes, BadEncoding.

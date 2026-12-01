<!-- GENERATED FILE
Generator: scripts/gen_aegis_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# to_text (AEGIS-a21)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-aegis/src/ledger.rs`.

## Tier 1: Beginner

Implements `to_text`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; the output is pure text

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-aegis

## Silent Failure Checklist

- Fallbacks: none.
- Truncation: field spellings are fixed per fact variant.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none.

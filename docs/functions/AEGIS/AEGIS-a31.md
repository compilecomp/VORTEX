<!-- GENERATED FILE
Generator: scripts/gen_aegis_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# ledger_text_and_scope (AEGIS-a31)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-aegis/src/ledger.rs`.

## Tier 1: Beginner

Implements `ledger_text_and_scope`.

Why it exists: Documented in the function's CEP block.

If it fails: a failed assert aborts the test binary; serialization must stay stable and scope gating must hold

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-aegis

## Silent Failure Checklist

- Fallbacks: none; the serialized text and the audit report are asserted directly.
- Truncation: field spellings are fixed per fact variant.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; the audit is typed.

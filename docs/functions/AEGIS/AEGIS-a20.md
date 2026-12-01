<!-- GENERATED FILE
Generator: scripts/gen_aegis_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# audit (AEGIS-a20)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-aegis/src/ledger.rs`.

## Tier 1: Beginner

Implements `audit`.

Why it exists: Documented in the function's CEP block.

If it fails: reports typed AuditFailure values; stale entries are never trusted

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-aegis

## Silent Failure Checklist

- Fallbacks: StaleScope entries are re-expanded by the caller (invariant 6).
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; failures are typed.

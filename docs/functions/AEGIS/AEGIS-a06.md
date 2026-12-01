<!-- GENERATED FILE
Generator: scripts/gen_aegis_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# revoke (AEGIS-a06)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-aegis/src/lease.rs`.

## Tier 1: Beginner

Implements `revoke`.

Why it exists: Documented in the function's CEP block.

If it fails: returns Wait when quiescence fails; the lease stays live

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-aegis

## Silent Failure Checklist

- Fallbacks: Wait is the documented caller-side block; Unleased for uncovered families.
- Truncation: none documented; thread ids and pcs are u64.
- Wrapping: the generation bump is u64 addition; tested inputs stay bounded.
- Error codes: none; outcomes are typed RevokeOutcome values.

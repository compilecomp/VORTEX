<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# Vom::revoke_exposure (BABEL-a14)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/exposure.rs`.

## Tier 1: Beginner

Implements `Vom::revoke_exposure`.

Why it exists: Documented in the function's CEP block.

If it fails: returns KIND_BAD_REFERENCE for an unknown cell

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: none; revocation bumps the generation; held references stay valid.
- Truncation: generations are u64 counters.
- Wrapping: generation bumps wrap only at u64::MAX by construction.
- Error codes: VomError kind KIND_BAD_REFERENCE.

<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# Vom::weak_ref (BABEL-a16)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/roots.rs`.

## Tier 1: Beginner

Implements `Vom::weak_ref`.

Why it exists: Documented in the function's CEP block.

If it fails: returns KIND_BAD_REFERENCE for invalid words

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: none; the referent token is assigned eagerly.
- Truncation: weak ids are u64 table indexes.
- Wrapping: id assignment wraps only at u64::MAX by construction.
- Error codes: VomError kind KIND_BAD_REFERENCE.

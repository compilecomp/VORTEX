<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# IdentityTable::identity_of (BABEL-a07)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/identity.rs`.

## Tier 1: Beginner

Implements `IdentityTable::identity_of`.

Why it exists: Documented in the function's CEP block.

If it fails: returns KIND_BAD_REFERENCE for the null or out-of-window offset

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: none; existing tokens are returned unchanged.
- Truncation: tokens are 64-bit words with a fixed high tag.
- Wrapping: the token counter increments; u64 exhaustion is unreachable for model sizes.
- Error codes: VomError kind KIND_BAD_REFERENCE.

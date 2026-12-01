<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# Vom::weak_get (BABEL-a17)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/roots.rs`.

## Tier 1: Beginner

Implements `Vom::weak_get`.

Why it exists: Documented in the function's CEP block.

If it fails: returns KIND_BAD_REFERENCE for unknown ids; a cleared entry yields None

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: none; resolution goes through the token plane.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: VomError kind KIND_BAD_REFERENCE.

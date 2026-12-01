<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# Vom::new (BABEL-a01)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/vom.rs`.

## Tier 1: Beginner

Implements `Vom::new`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; the arena is a fixed allocation

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: none.
- Truncation: model sizes are usize with checked runtime constructors.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; initialization is total.

<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# JsLens::set_prop (BABEL-a29)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/lens_js.rs`.

## Tier 1: Beginner

Implements `JsLens::set_prop`.

Why it exists: Documented in the function's CEP block.

If it fails: returns KIND_FROZEN_WRITE on frozen descriptors and KIND_BAD_REFERENCE for invalid words

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: an existing key overwrites in place; a new key performs the shape transition.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: VomError kinds KIND_FROZEN_WRITE, KIND_BAD_REFERENCE.

<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# JsLens::define_shape (BABEL-a27)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/lens_js.rs`.

## Tier 1: Beginner

Implements `JsLens::define_shape`.

Why it exists: Documented in the function's CEP block.

If it fails: returns KIND_BAD_REFERENCE when the parent id is unknown

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: existing sibling transitions are reused; prototype derivations allocate fresh shapes.
- Truncation: shape ids are u32 dense indices.
- Wrapping: no wrapping arithmetic documented.
- Error codes: VomError kind KIND_BAD_REFERENCE.

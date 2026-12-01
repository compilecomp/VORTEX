<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# PyLens::getattr (BABEL-a25)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/lens_python.rs`.

## Tier 1: Beginner

Implements `PyLens::getattr`.

Why it exists: Documented in the function's CEP block.

If it fails: returns KIND_KEY_MISSING when the fast path misses and no gated fallback applies; KIND_BAD_REFERENCE for invalid words

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: the gated fallback consults the modeled getattr results.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: VomError kinds KIND_KEY_MISSING, KIND_BAD_REFERENCE.

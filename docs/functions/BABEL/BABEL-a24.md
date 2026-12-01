<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# PyIter::next (BABEL-a24)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/lens_python.rs`.

## Tier 1: Beginner

Implements `PyIter::next`.

Why it exists: Documented in the function's CEP block.

If it fails: returns KIND_ITERATION_CHANGED when the live version counter differs from the snapshot version; KIND_BAD_REFERENCE for an invalid word

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: none; the iterator refuses instead of skipping or repeating entries.
- Truncation: none documented.
- Wrapping: the snapshot position advances by one per step.
- Error codes: VomError kinds KIND_ITERATION_CHANGED, KIND_BAD_REFERENCE.

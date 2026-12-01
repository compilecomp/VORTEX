<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# PyLens::py_int (BABEL-a22)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/lens_python.rs`.

## Tier 1: Beginner

Implements `PyLens::py_int`.

Why it exists: Documented in the function's CEP block.

If it fails: returns KIND_OUT_OF_MEMORY on allocation exhaustion and KIND_BAD_REFERENCE on encode failures

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: small ints use the cache; in-range immediates take the NV-1 fast path; out-of-window values box.
- Truncation: the payload preserves the exact i64; no truncation in either direction.
- Wrapping: no wrapping arithmetic documented.
- Error codes: VomError kinds KIND_OUT_OF_MEMORY, KIND_BAD_REFERENCE.

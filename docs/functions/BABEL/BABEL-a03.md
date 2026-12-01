<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# Vom::alloc_object (BABEL-a03)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/vom.rs`.

## Tier 1: Beginner

Implements `Vom::alloc_object`.

Why it exists: Documented in the function's CEP block.

If it fails: returns KIND_OUT_OF_MEMORY when regions and TLABs are exhausted; KIND_BAD_REFERENCE on encode or stamp failure

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: none; the object is never partially published.
- Truncation: sizes are usize with runtime-checked stamping.
- Wrapping: no wrapping arithmetic documented.
- Error codes: VomError kinds KIND_OUT_OF_MEMORY, KIND_BAD_REFERENCE.

<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# PyLens::dict_set (BABEL-a23)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/lens_python.rs`.

## Tier 1: Beginner

Implements `PyLens::dict_set`.

Why it exists: Documented in the function's CEP block.

If it fails: returns KIND_FROZEN_WRITE on frozen descriptors and KIND_BAD_REFERENCE for invalid words

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: none; the entry is written or refused.
- Truncation: none documented.
- Wrapping: the version counter increments on growth; u64 exhaustion is unreachable for model sizes.
- Error codes: VomError kinds KIND_FROZEN_WRITE, KIND_BAD_REFERENCE.

<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# Vom::collect (BABEL-a19)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/roots.rs`.

## Tier 1: Beginner

Implements `Vom::collect`.

Why it exists: Documented in the function's CEP block.

If it fails: returns KIND_BAD_REFERENCE for invalid held references and KIND_OUT_OF_MEMORY mapped from the collector

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: none; the reconciliation is all-or-nothing per collection.
- Truncation: offsets are u64 within the 48-bit window.
- Wrapping: no wrapping arithmetic documented.
- Error codes: VomError kinds KIND_BAD_REFERENCE, KIND_OUT_OF_MEMORY.

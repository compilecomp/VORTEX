<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# Vom::set_field (BABEL-a06)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/vom.rs`.

## Tier 1: Beginner

Implements `Vom::set_field`.

Why it exists: Documented in the function's CEP block.

If it fails: returns KIND_FROZEN_WRITE on frozen descriptors, KIND_MONITOR_CONTENDED on a conflicting hold, KIND_BAD_REFERENCE for invalid words or indexes

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: none; the write either lands under the exclusive monitor or refuses.
- Truncation: none documented; slot indexes are usize bounds-checked.
- Wrapping: no wrapping arithmetic documented.
- Error codes: VomError kinds KIND_FROZEN_WRITE, KIND_MONITOR_CONTENDED, KIND_BAD_REFERENCE.

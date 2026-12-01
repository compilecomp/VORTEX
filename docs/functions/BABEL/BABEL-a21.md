<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# Vom::interop_call (BABEL-a21)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/calls.rs`.

## Tier 1: Beginner

Implements `Vom::interop_call`.

Why it exists: Documented in the function's CEP block.

If it fails: returns KIND_CAPABILITY_VIOLATION without PERM_POLYGLOT_EXPORT and KIND_BAD_REFERENCE for unknown context ids

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: none; the crossing either counts a shim transit or refuses.
- Truncation: crossing counters are u64.
- Wrapping: counter increments wrap only at u64::MAX by construction.
- Error codes: VomError kinds KIND_CAPABILITY_VIOLATION, KIND_BAD_REFERENCE.

<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# Vom::alloc_string (BABEL-a04)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/vom.rs`.

## Tier 1: Beginner

Implements `Vom::alloc_string`.

Why it exists: Documented in the function's CEP block.

If it fails: returns KIND_OUT_OF_MEMORY on allocation exhaustion

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: none; encoding is total over every u16 sequence.
- Truncation: length and flags are masked to 32-bit payload halves by contract.
- Wrapping: no wrapping arithmetic documented.
- Error codes: VomError kind KIND_OUT_OF_MEMORY.

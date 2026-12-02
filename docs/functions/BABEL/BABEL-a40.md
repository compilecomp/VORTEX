<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# Vom::string_bytes (BABEL-a40)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/vom.rs`.

## Tier 1: Beginner

Implements `Vom::string_bytes`.

Why it exists: Documented in the function's CEP block.

If it fails: KIND_BAD_REFERENCE for non-string words

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: the string descriptor is interned and frozen at allocation.
- Truncation: O(words); returns canonical bytes with header flags.
- Wrapping: reads payload slots below the object size header.
- Error codes: cargo test -p vortex-babel.

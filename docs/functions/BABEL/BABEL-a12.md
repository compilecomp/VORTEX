<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# Vom::expose (BABEL-a12)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/exposure.rs`.

## Tier 1: Beginner

Implements `Vom::expose`.

Why it exists: Documented in the function's CEP block.

If it fails: returns KIND_CAPABILITY_VIOLATION without PERM_FOREIGN_EXPOSE and KIND_BAD_REFERENCE for invalid words or unknown contexts

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: none; the grant either records a cell or refuses.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: VomError kinds KIND_CAPABILITY_VIOLATION, KIND_BAD_REFERENCE.

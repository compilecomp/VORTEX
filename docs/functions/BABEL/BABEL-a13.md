<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# Vom::cross (BABEL-a13)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/exposure.rs`.

## Tier 1: Beginner

Implements `Vom::cross`.

Why it exists: Documented in the function's CEP block.

If it fails: returns KIND_REVOKED_EXPOSURE for a stale generation and KIND_BAD_REFERENCE for unknown cells or encode failures

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: none; revoked cells fail immediately and loudly.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: VomError kinds KIND_REVOKED_EXPOSURE, KIND_BAD_REFERENCE.

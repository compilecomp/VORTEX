<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# Vom::intern_descriptor (BABEL-a02)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/vom.rs`.

## Tier 1: Beginner

Implements `Vom::intern_descriptor`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; interning deduplicates or appends

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: none; an identical descriptor returns the existing id.
- Truncation: ids narrow to u32 over model descriptor counts.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; interning never fails.

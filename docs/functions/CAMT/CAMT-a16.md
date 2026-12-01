<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# layout_pinned (CAMT-a16)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-camt/src/dslo.rs`.

## Tier 1: Beginner

Implements `layout_pinned`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; the predicate is total over TypeFacts

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: under-decided facts pin the layout (the conservative tri-state reading).
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none.

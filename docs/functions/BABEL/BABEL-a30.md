<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# JsLens::js_number (BABEL-a30)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/lens_js.rs`.

## Tier 1: Beginner

Implements `JsLens::js_number`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; every f64 has an encoding

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: the SMI fast path applies to true int32 values only.
- Truncation: the payload is the exact binary64 bit pattern; -0 stays a double.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none.

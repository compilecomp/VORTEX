<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# JsLens::get_prop (BABEL-a28)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/lens_js.rs`.

## Tier 1: Beginner

Implements `JsLens::get_prop`.

Why it exists: Documented in the function's CEP block.

If it fails: returns KIND_JS_TYPE_ERROR when the prototype chain exceeds the configured depth bound; KIND_BAD_REFERENCE for invalid words

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: IC fast path, then the shape chain, then the property-map scan, then the bounded prototype walk.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: VomError kinds KIND_JS_TYPE_ERROR, KIND_BAD_REFERENCE.

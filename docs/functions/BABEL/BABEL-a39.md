<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# strings::wtf8_to_utf16 (BABEL-a39)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/strings.rs`.

## Tier 1: Beginner

Implements `strings::wtf8_to_utf16`.

Why it exists: Documented in the function's CEP block.

If it fails: None for malformed WTF-8 input

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: input bytes use the WTF-8 superset encoding.
- Truncation: O(bytes); output is a u16 unit vector.
- Wrapping: surrogate pairs decode from the four-byte WTF-8 form.
- Error codes: none.

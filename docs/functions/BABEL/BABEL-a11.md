<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# strings::wtf8_from_utf16 (BABEL-a11)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/strings.rs`.

## Tier 1: Beginner

Implements `strings::wtf8_from_utf16`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; every u16 sequence has a WTF-8 image

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: none.
- Truncation: code points are u32; WTF-8 forms are bounded at four bytes.
- Wrapping: surrogate pairing uses checked shifts over the UTF-16 ranges.
- Error codes: none.

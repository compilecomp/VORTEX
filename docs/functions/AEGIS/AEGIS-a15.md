<!-- GENERATED FILE
Generator: scripts/gen_aegis_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# fuse_member (AEGIS-a15)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-aegis/src/guards.rs`.

## Tier 1: Beginner

Implements `fuse_member`.

Why it exists: Documented in the function's CEP block.

If it fails: returns None when the guard does not state-dominate the member; the member stays checked

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-aegis

## Silent Failure Checklist

- Fallbacks: none; a refused fusion leaves the annotation attached.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none.

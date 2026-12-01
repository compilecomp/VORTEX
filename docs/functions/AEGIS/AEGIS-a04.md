<!-- GENERATED FILE
Generator: scripts/gen_aegis_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# scope_current (AEGIS-a04)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-aegis/src/facts.rs`.

## Tier 1: Beginner

Implements `scope_current`.

Why it exists: Documented in the function's CEP block.

If it fails: returns false; an out-of-scope proof is unusable, never guessed current

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-aegis

## Silent Failure Checklist

- Fallbacks: none; re-derivation requires re-proving under the new versions.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; the verdict is boolean.

<!-- GENERATED FILE
Generator: scripts/gen_aegis_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# candidates (AEGIS-a02)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-aegis/src/checks.rs`.

## Tier 1: Beginner

Implements `candidates`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; every site is classified candidate or excluded

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-aegis

## Silent Failure Checklist

- Fallbacks: excluded sites are returned in the second list, never dropped silently.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; the filter is total.

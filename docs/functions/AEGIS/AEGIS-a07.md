<!-- GENERATED FILE
Generator: scripts/gen_aegis_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# solve (AEGIS-a07)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-aegis/src/solve.rs`.

## Tier 1: Beginner

Implements `solve`.

Why it exists: Documented in the function's CEP block.

If it fails: returns Retained with a typed reason; no site is skipped

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-aegis

## Silent Failure Checklist

- Fallbacks: none; every site gets exactly one outcome.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; outcomes are typed SolveOutcome values.

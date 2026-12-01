<!-- GENERATED FILE
Generator: scripts/gen_aegis_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# solve_type (AEGIS-a10)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-aegis/src/solve.rs`.

## Tier 1: Beginner

Implements `solve_type`.

Why it exists: Documented in the function's CEP block.

If it fails: returns Retained(RetainReason::NoFacts) when no refined type inhabits the target

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-aegis

## Silent Failure Checklist

- Fallbacks: the speculative type-test plan under profile support.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; outcomes are typed.

<!-- GENERATED FILE
Generator: scripts/gen_aegis_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# solve_bounds (AEGIS-a08)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-aegis/src/solve.rs`.

## Tier 1: Beginner

Implements `solve_bounds`.

Why it exists: Documented in the function's CEP block.

If it fails: returns a typed RetainReason: range, length, overflow, or tier gap

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-aegis

## Silent Failure Checklist

- Fallbacks: the speculative plan downgrade when a profile supports the site.
- Truncation: bounds arithmetic is i64/u64 with a checked multiply-add side condition.
- Wrapping: checked_mul/checked_add; an unprovable side condition downgrades the class.
- Error codes: none; outcomes are typed.

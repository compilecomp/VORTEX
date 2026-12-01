<!-- GENERATED FILE
Generator: scripts/gen_aegis_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# solve_capability (AEGIS-a11)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-aegis/src/solve.rs`.

## Tier 1: Beginner

Implements `solve_capability`.

Why it exists: Documented in the function's CEP block.

If it fails: typed RetainReason: NotLeased, LeasePoisoned, NoAdmission, AttenuationPresent, NoGrant, PermissionsInsufficient, ExtentExceeded, or TierRestriction

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-aegis

## Silent Failure Checklist

- Fallbacks: the unleased policy reduces to a generation+permission guard when the profile supports it.
- Truncation: extent and range comparisons are i64.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; outcomes are typed.

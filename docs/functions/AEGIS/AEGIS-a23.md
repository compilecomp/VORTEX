<!-- GENERATED FILE
Generator: scripts/gen_aegis_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# prepare_capability_leases (AEGIS-a23)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-aegis/src/eliminate.rs`.

## Tier 1: Beginner

Implements `prepare_capability_leases`.

Why it exists: Documented in the function's CEP block.

If it fails: families in violation get no NoAttenuation fact and keep their checks

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-aegis

## Silent Failure Checklist

- Fallbacks: lease registration is skipped when the policy disables it or a lease already covers the family.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none.

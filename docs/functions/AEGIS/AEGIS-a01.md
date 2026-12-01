<!-- GENERATED FILE
Generator: scripts/gen_aegis_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# build_check_node (AEGIS-a01)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-aegis/src/checks.rs`.

## Tier 1: Beginner

Implements `build_check_node`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; the produced carrier verifies when state_producer satisfies the state-edge rules

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-aegis

## Silent Failure Checklist

- Fallbacks: none; the carrier is either built or the caller never had a site.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; construction is total.

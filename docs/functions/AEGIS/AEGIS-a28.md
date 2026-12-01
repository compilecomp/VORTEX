<!-- GENERATED FILE
Generator: scripts/gen_aegis_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# candidates_exclude_non_builtin_and_tainted (AEGIS-a28)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-aegis/src/checks.rs`.

## Tier 1: Beginner

Implements `candidates_exclude_non_builtin_and_tainted`.

Why it exists: Documented in the function's CEP block.

If it fails: a failed assert aborts the test binary; non-builtin and call-tainted sites must stay excluded

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-aegis

## Silent Failure Checklist

- Fallbacks: none; excluded ids are asserted against the expected list.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none; the filter is total.

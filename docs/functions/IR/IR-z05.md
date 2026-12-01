<!-- GENERATED FILE
Generator: scripts/gen_z_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# verify_heapless (IR-z05)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-ugb/src/effects.rs`.

## Tier 1: Beginner

Implements `verify_heapless`.

Why it exists: Documented in the function's CEP block.

If it fails: The first offending method, deterministically in method then offset order.

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: The program passed the 6.9 verifier.

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the function declares no failure points.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: none; the function declares no failure points.

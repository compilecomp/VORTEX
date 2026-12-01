<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# compute_node_delta (DICE-a15)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-dice/src/delta.rs`.

## Tier 1: Beginner

Implements `compute_node_delta`.

Why it exists: Documented in the function's CEP block.

If it fails: Total: legacy diffs yield a total kill; unmatched structure can only widen the kill set.

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: Total: legacy diffs yield a total kill; unmatched structure can only widen the kill set.

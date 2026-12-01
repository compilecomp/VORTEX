<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# gather_cost_cycles (CAMT-a01)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-camt/src/hierarchy.rs`.

## Tier 1: Beginner

Implements `gather_cost_cycles`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; a non-positive throughput is clamped to a small positive value

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the cost is computed or clamped.
- Truncation: float-to-int casts floor the latency term; inputs are model sizes.
- Wrapping: no wrapping arithmetic documented.
- Error codes: none.

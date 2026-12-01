<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# session_check (KERNELIS-a08)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-kernelis/src/budget.rs`.

## Tier 1: Beginner

Implements `session_check`.

Why it exists: Documented in the function's CEP block.

If it fails: cannot fail; cancel is reported before deadline at each check

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; the closed outcome set is Continue, Deadline, Cancelled.
- Truncation: none documented.
- Wrapping: saturating arithmetic on spent-time accumulation.
- Error codes: none; the outcome is a CheckOutcome value.

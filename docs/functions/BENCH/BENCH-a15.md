<!-- GENERATED FILE
Generator: scripts/gen_bench_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# run (BENCH-a15)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-bench/src/kernelis.rs`.

## Tier 1: Beginner

Implements `run`.

Why it exists: Documented in the function's CEP block.

If it fails: A failed execute with a non-integer result contributes zero for that execution; the checksum exposes it.

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo run -q -p vortex-bench

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: A failed execute with a non-integer result contributes zero for that execution; the checksum exposes it.

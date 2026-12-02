<!-- GENERATED FILE
Generator: scripts/gen_pass_memory_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# store_to_load_forwarding (JIT-a221)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-memory/src/mem_opt.rs`.

## Tier 1: Beginner

Implements `store_to_load_forwarding`.

Why it exists: The reload is pure overhead when its value is provably the stored one; promotion exposes register moves to later passes.

If it fails: Cannot fail; every ambiguity keeps the load.

## Tier 2: Silicon Reality

Cost: O(|N| * edges).

Assumptions: Load = [address], Store = [address, value]; single-region footprints are fresh non-escaping regions (from the alias facts).

Evidence: cargo test -p vortex-passes-memory

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.

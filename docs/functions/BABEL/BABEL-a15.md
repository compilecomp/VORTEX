<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# ForeignRootTable::register (BABEL-a15)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/roots.rs`.

## Tier 1: Beginner

Implements `ForeignRootTable::register`.

Why it exists: Documented in the function's CEP block.

If it fails: returns KIND_CAPABILITY_VIOLATION without PERM_FOREIGN_ROOT

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: none; registration is the only path from native memory into the GC.
- Truncation: ids are u64 counters.
- Wrapping: id increments wrap only at u64::MAX by construction.
- Error codes: VomError kind KIND_CAPABILITY_VIOLATION.

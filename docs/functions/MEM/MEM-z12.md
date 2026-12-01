<!-- GENERATED FILE
Generator: scripts/gen_z_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# unwind_to_root (MEM-z12)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-runtime/src/eh.rs`.

## Tier 1: Beginner

Implements `unwind_to_root`.

Why it exists: Documented in the function's CEP block.

If it fails: UnwindOutcome::ThreadTerminate without a root.

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: slots carries the execute-root stack of the thread.

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; failures surface as the typed errors listed below, never silent fallbacks.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: UnwindOutcome::ThreadTerminate.

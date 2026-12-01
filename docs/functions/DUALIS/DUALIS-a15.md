<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# dispatch_call (DUALIS-a15)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-dualis/src/dispatch.rs`.

## Tier 1: Beginner

Implements `dispatch_call`.

Why it exists: Documented in the function's CEP block.

If it fails: errors on unknown slots; violations produce deopt outcomes

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: none; guard failures and fired entries route to the deopt path.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: DispatchError::NoSuchSlot; violations yield GuardFailed or LedgerFired outcomes.

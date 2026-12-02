<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# affine_schedule (JIT-a164)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/loop_higher.rs`.

## Tier 1: Beginner

Implements `affine_schedule`.

Why it exists: Affine scheduling is the polyhedral transform engine (catalogue 110); legality is exact over the given dependences.

If it fails: None when the statement count exceeds the search horizon (more than four) or no assignment satisfies the constraints.

## Tier 2: Silicon Reality

Cost: O(12^S * d) for S statements and d dependences, S <= 4.

Assumptions: Dependences come from dependence_distances over the same access list; at most four statements are scheduled.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: None when the statement count exceeds the search horizon (more than four) or no assignment satisfies the constraints.

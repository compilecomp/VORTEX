#!/usr/bin/env python3
"""Generates the AEGIS Rosetta doc files and the registry fragment.

Each CEP:ID gets docs/functions/AEGIS/<ID>.md in the exact format of
docs/functions/IR/IR-a01.md, plus one entry in
crates/vortex-aegis/registry.frags.json.
"""
import json
import os

ROOT = "/home/z/my-project"
DOC_DIR = os.path.join(ROOT, "docs/functions/AEGIS")
FRAG = os.path.join(ROOT, "crates/vortex-aegis/registry.frags.json")

# (id, function, file, if_it_fails, fallbacks, truncation, wrapping, error_codes)
ROWS = [
    ("AEGIS-a01", "build_check_node", "crates/vortex-aegis/src/checks.rs",
     "cannot fail; the produced carrier verifies when state_producer satisfies the state-edge rules",
     "none; the carrier is either built or the caller never had a site.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none; construction is total."),
    ("AEGIS-a02", "candidates", "crates/vortex-aegis/src/checks.rs",
     "cannot fail; every site is classified candidate or excluded",
     "excluded sites are returned in the second list, never dropped silently.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none; the filter is total."),
    ("AEGIS-a03", "facts_for", "crates/vortex-aegis/src/facts.rs",
     "cannot fail; returns an empty list for unknown nodes",
     "none.",
     "none documented; node ids are usize-backed.",
     "no wrapping arithmetic documented.",
     "none; the query never fails."),
    ("AEGIS-a04", "scope_current", "crates/vortex-aegis/src/facts.rs",
     "returns false; an out-of-scope proof is unusable, never guessed current",
     "none; re-derivation requires re-proving under the new versions.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none; the verdict is boolean."),
    ("AEGIS-a05", "no_attenuation_violation", "crates/vortex-aegis/src/lease.rs",
     "returns true (violated); capability proofs must not apply",
     "none.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none; the verdict is boolean."),
    ("AEGIS-a06", "revoke", "crates/vortex-aegis/src/lease.rs",
     "returns Wait when quiescence fails; the lease stays live",
     "Wait is the documented caller-side block; Unleased for uncovered families.",
     "none documented; thread ids and pcs are u64.",
     "the generation bump is u64 addition; tested inputs stay bounded.",
     "none; outcomes are typed RevokeOutcome values."),
    ("AEGIS-a07", "solve", "crates/vortex-aegis/src/solve.rs",
     "returns Retained with a typed reason; no site is skipped",
     "none; every site gets exactly one outcome.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none; outcomes are typed SolveOutcome values."),
    ("AEGIS-a08", "solve_bounds", "crates/vortex-aegis/src/solve.rs",
     "returns a typed RetainReason: range, length, overflow, or tier gap",
     "the speculative plan downgrade when a profile supports the site.",
     "bounds arithmetic is i64/u64 with a checked multiply-add side condition.",
     "checked_mul/checked_add; an unprovable side condition downgrades the class.",
     "none; outcomes are typed."),
    ("AEGIS-a09", "solve_null", "crates/vortex-aegis/src/solve.rs",
     "returns Retained(RetainReason::NoFacts) when no producer applies",
     "the speculative null-test plan under profile support.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none; outcomes are typed."),
    ("AEGIS-a10", "solve_type", "crates/vortex-aegis/src/solve.rs",
     "returns Retained(RetainReason::NoFacts) when no refined type inhabits the target",
     "the speculative type-test plan under profile support.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none; outcomes are typed."),
    ("AEGIS-a11", "solve_capability", "crates/vortex-aegis/src/solve.rs",
     "typed RetainReason: NotLeased, LeasePoisoned, NoAdmission, AttenuationPresent, NoGrant, PermissionsInsufficient, ExtentExceeded, or TierRestriction",
     "the unleased policy reduces to a generation+permission guard when the profile supports it.",
     "extent and range comparisons are i64.",
     "no wrapping arithmetic documented.",
     "none; outcomes are typed."),
    ("AEGIS-a12", "plan_speculative", "crates/vortex-aegis/src/solve.rs",
     "returns None when profile, hygiene, or scope fails",
     "the caller retains the check.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none; the plan is Some or None."),
    ("AEGIS-a13", "state_reaches", "crates/vortex-aegis/src/guards.rs",
     "returns false when the chain does not reach the ancestor",
     "none.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none; the verdict is boolean."),
    ("AEGIS-a14", "insert_guard", "crates/vortex-aegis/src/guards.rs",
     "cannot fail; the rewired graph verifies after the call",
     "the chain producer defaults to NodeId(0) when the site has no state edge on the region.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none."),
    ("AEGIS-a15", "fuse_member", "crates/vortex-aegis/src/guards.rs",
     "returns None when the guard does not state-dominate the member; the member stays checked",
     "none; a refused fusion leaves the annotation attached.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none."),
    ("AEGIS-a16", "verify_guard_barriers", "crates/vortex-aegis/src/guards.rs",
     "returns Err with the first violation in guard-id order",
     "none.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none; violations are typed BarrierViolation values."),
    ("AEGIS-a17", "record_failure", "crates/vortex-aegis/src/guards.rs",
     "returns false for unknown guard ids",
     "none.",
     "none documented; failure counters are u64.",
     "counter addition follows u64 overflow panics in debug and wrapping in release; the model keeps inputs bounded.",
     "none; the verdict is boolean."),
    ("AEGIS-a18", "record_proven", "crates/vortex-aegis/src/ledger.rs",
     "cannot fail; entries are append-only",
     "none.",
     "none documented; sequence numbers are u64.",
     "sequence addition follows u64 overflow panics in debug and wrapping in release; the model keeps inputs bounded.",
     "none."),
    ("AEGIS-a19", "record_speculative", "crates/vortex-aegis/src/ledger.rs",
     "cannot fail; entries are append-only",
     "none.",
     "none documented; sequence numbers are u64.",
     "sequence addition follows u64 overflow panics in debug and wrapping in release; the model keeps inputs bounded.",
     "none."),
    ("AEGIS-a20", "audit", "crates/vortex-aegis/src/ledger.rs",
     "reports typed AuditFailure values; stale entries are never trusted",
     "StaleScope entries are re-expanded by the caller (invariant 6).",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none; failures are typed."),
    ("AEGIS-a21", "to_text", "crates/vortex-aegis/src/ledger.rs",
     "cannot fail; the output is pure text",
     "none.",
     "field spellings are fixed per fact variant.",
     "no wrapping arithmetic documented.",
     "none."),
    ("AEGIS-a22", "run_elimination", "crates/vortex-aegis/src/eliminate.rs",
     "retained outcomes are typed; the report carries barrier and graph verdicts",
     "erasure is refused with ChainUnwired when the carrier has no state edge; refused fusion keeps the check (DominanceMissing).",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none; every candidate gets one typed SiteOutcome."),
    ("AEGIS-a23", "prepare_capability_leases", "crates/vortex-aegis/src/eliminate.rs",
     "families in violation get no NoAttenuation fact and keep their checks",
     "lease registration is skipped when the policy disables it or a lease already covers the family.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none."),
    ("AEGIS-a27", "fact_references", "crates/vortex-aegis/src/facts.rs",
     "returns false for facts without the node in any operand position",
     "none.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none; the predicate never fails."),
    ("AEGIS-a28", "candidates_exclude_non_builtin_and_tainted", "crates/vortex-aegis/src/checks.rs",
     "a failed assert aborts the test binary; non-builtin and call-tainted sites must stay excluded",
     "none; excluded ids are asserted against the expected list.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none; the filter is total."),
    ("AEGIS-a29", "apply_speculative", "crates/vortex-aegis/src/eliminate.rs",
     "returns None on fusion containment failure; the member stays checked",
     "a refused fusion keeps the site's annotation; insertion places a barrier-flagged guard at the chain position.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none; the plan resolves to Some or None."),
    ("AEGIS-a30", "rederive_capability", "crates/vortex-aegis/src/ledger.rs",
     "returns Err at the first broken capability condition",
     "typed Err text for a missing no-attenuation, grant, admission, mask coverage, or extent failure.",
     "none documented; extents are i64.",
     "no wrapping arithmetic documented.",
     "none; failures are typed Err values."),
    ("AEGIS-a31", "ledger_text_and_scope", "crates/vortex-aegis/src/ledger.rs",
     "a failed assert aborts the test binary; serialization must stay stable and scope gating must hold",
     "none; the serialized text and the audit report are asserted directly.",
     "field spellings are fixed per fact variant.",
     "no wrapping arithmetic documented.",
     "none; the audit is typed."),
    ("AEGIS-a32", "proven_bounds", "crates/vortex-aegis/src/solve.rs",
     "returns None when no length path applies; the caller downgrades",
     "typed retain reasons: RangeNotBelowLength or an unprovable overflow side condition.",
     "bounds arithmetic is i64/u64 with a checked multiply-add side condition.",
     "checked_mul/checked_add; an unprovable side condition downgrades the class.",
     "none; outcomes are typed."),
]

HEADER = """<!-- GENERATED FILE
Generator: scripts/gen_aegis_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# {fn} ({id})

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `{path}`.

## Tier 1: Beginner

Implements `{fn}`.

Why it exists: Documented in the function's CEP block.

If it fails: {fails}

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-aegis

## Silent Failure Checklist

- Fallbacks: {fallbacks}
- Truncation: {truncation}
- Wrapping: {wrapping}
- Error codes: {errors}
"""

os.makedirs(DOC_DIR, exist_ok=True)
frag = {}
for rid, fn, path, fails, fb, tr, wr, er in ROWS:
    doc = HEADER.format(fn=fn, id=rid, path=path, fails=fails, fallbacks=fb, truncation=tr, wrapping=wr, errors=er)
    with open(os.path.join(DOC_DIR, rid + ".md"), "w") as f:
        f.write(doc)
    frag[rid] = {"domain": "AEGIS", "function": fn, "path": path}
with open(FRAG, "w") as f:
    json.dump(frag, f, indent=2, sort_keys=True)
    f.write("\n")
print("wrote", len(ROWS), "docs and", len(frag), "registry entries")

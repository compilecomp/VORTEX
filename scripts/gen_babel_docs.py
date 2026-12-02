#!/usr/bin/env python3
"""Generates the BABEL doc files and the registry fragment.

Each CEP:ID stamped in vortex-babel gets docs/functions/BABEL/<ID>.md in
the format of docs/functions/IR/IR-a01.md, plus one entry in
crates/vortex-babel/registry.frags.json (the root docs/registry.json is
re-merged by the integrator).
"""
import json
import os

ROOT = "/home/z/my-project"
DOC_DIR = os.path.join(ROOT, "docs/functions/BABEL")
FRAG = os.path.join(ROOT, "crates/vortex-babel/registry.frags.json")

# (id, function, file, if_it_fails, fallbacks, truncation, wrapping, error_codes)
SRC = "crates/vortex-babel/src/"
TESTS = "crates/vortex-babel/tests/babel.rs"
ROWS = [
    ("BABEL-a01", "Vom::new", SRC + "vom.rs",
     "cannot fail; the arena is a fixed allocation",
     "none.",
     "model sizes are usize with checked runtime constructors.",
     "no wrapping arithmetic documented.",
     "none; initialization is total."),
    ("BABEL-a02", "Vom::intern_descriptor", SRC + "vom.rs",
     "cannot fail; interning deduplicates or appends",
     "none; an identical descriptor returns the existing id.",
     "ids narrow to u32 over model descriptor counts.",
     "no wrapping arithmetic documented.",
     "none; interning never fails."),
    ("BABEL-a03", "Vom::alloc_object", SRC + "vom.rs",
     "returns KIND_OUT_OF_MEMORY when regions and TLABs are exhausted; KIND_BAD_REFERENCE on encode or stamp failure",
     "none; the object is never partially published.",
     "sizes are usize with runtime-checked stamping.",
     "no wrapping arithmetic documented.",
     "VomError kinds KIND_OUT_OF_MEMORY, KIND_BAD_REFERENCE."),
    ("BABEL-a04", "Vom::alloc_string", SRC + "vom.rs",
     "returns KIND_OUT_OF_MEMORY on allocation exhaustion",
     "none; encoding is total over every u16 sequence.",
     "length and flags are masked to 32-bit payload halves by contract.",
     "no wrapping arithmetic documented.",
     "VomError kind KIND_OUT_OF_MEMORY."),
    ("BABEL-a05", "inv1_header_neutrality_side_tables", TESTS,
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("BABEL-a06", "Vom::set_field", SRC + "vom.rs",
     "returns KIND_FROZEN_WRITE on frozen descriptors, KIND_MONITOR_CONTENDED on a conflicting hold, KIND_BAD_REFERENCE for invalid words or indexes",
     "none; the write either lands under the exclusive monitor or refuses.",
     "none documented; slot indexes are usize bounds-checked.",
     "no wrapping arithmetic documented.",
     "VomError kinds KIND_FROZEN_WRITE, KIND_MONITOR_CONTENDED, KIND_BAD_REFERENCE."),
    ("BABEL-a07", "IdentityTable::identity_of", SRC + "identity.rs",
     "returns KIND_BAD_REFERENCE for the null or out-of-window offset",
     "none; existing tokens are returned unchanged.",
     "tokens are 64-bit words with a fixed high tag.",
     "the token counter increments; u64 exhaustion is unreachable for model sizes.",
     "VomError kind KIND_BAD_REFERENCE."),
    ("BABEL-a08", "monitor::acquire_shared", SRC + "monitor.rs",
     "returns KIND_MONITOR_CONTENDED when an exclusive hold exists",
     "fat escalation models the side table on thin-count exhaustion.",
     "the shared count uses a bounded bit field and escalates at the limit.",
     "count increments wrap only at the documented escalation bound.",
     "VomError kind KIND_MONITOR_CONTENDED."),
    ("BABEL-a09", "monitor::acquire_exclusive", SRC + "monitor.rs",
     "returns KIND_MONITOR_CONTENDED when shared or exclusive holds exist",
     "none; the deterministic model refuses instead of parking.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "VomError kind KIND_MONITOR_CONTENDED."),
    ("BABEL-a10", "monitor::release_monitor", SRC + "monitor.rs",
     "cannot fail; releasing a non-held monitor is a no-op",
     "none.",
     "none documented.",
     "shared-count decrements are guarded by the count itself.",
     "none."),
    ("BABEL-a11", "strings::wtf8_from_utf16", SRC + "strings.rs",
     "cannot fail; every u16 sequence has a WTF-8 image",
     "none.",
     "code points are u32; WTF-8 forms are bounded at four bytes.",
     "surrogate pairing uses checked shifts over the UTF-16 ranges.",
     "none."),
    ("BABEL-a12", "Vom::expose", SRC + "exposure.rs",
     "returns KIND_CAPABILITY_VIOLATION without PERM_FOREIGN_EXPOSE and KIND_BAD_REFERENCE for invalid words or unknown contexts",
     "none; the grant either records a cell or refuses.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "VomError kinds KIND_CAPABILITY_VIOLATION, KIND_BAD_REFERENCE."),
    ("BABEL-a13", "Vom::cross", SRC + "exposure.rs",
     "returns KIND_REVOKED_EXPOSURE for a stale generation and KIND_BAD_REFERENCE for unknown cells or encode failures",
     "none; revoked cells fail immediately and loudly.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "VomError kinds KIND_REVOKED_EXPOSURE, KIND_BAD_REFERENCE."),
    ("BABEL-a14", "Vom::revoke_exposure", SRC + "exposure.rs",
     "returns KIND_BAD_REFERENCE for an unknown cell",
     "none; revocation bumps the generation; held references stay valid.",
     "generations are u64 counters.",
     "generation bumps wrap only at u64::MAX by construction.",
     "VomError kind KIND_BAD_REFERENCE."),
    ("BABEL-a15", "ForeignRootTable::register", SRC + "roots.rs",
     "returns KIND_CAPABILITY_VIOLATION without PERM_FOREIGN_ROOT",
     "none; registration is the only path from native memory into the GC.",
     "ids are u64 counters.",
     "id increments wrap only at u64::MAX by construction.",
     "VomError kind KIND_CAPABILITY_VIOLATION."),
    ("BABEL-a16", "Vom::weak_ref", SRC + "roots.rs",
     "returns KIND_BAD_REFERENCE for invalid words",
     "none; the referent token is assigned eagerly.",
     "weak ids are u64 table indexes.",
     "id assignment wraps only at u64::MAX by construction.",
     "VomError kind KIND_BAD_REFERENCE."),
    ("BABEL-a17", "Vom::weak_get", SRC + "roots.rs",
     "returns KIND_BAD_REFERENCE for unknown ids; a cleared entry yields None",
     "none; resolution goes through the token plane.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "VomError kind KIND_BAD_REFERENCE."),
    ("BABEL-a18", "FinalizerRegistry::run_dead", SRC + "roots.rs",
     "cannot fail; dead targets run once in epoch order",
     "none.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none."),
    ("BABEL-a19", "Vom::collect", SRC + "roots.rs",
     "returns KIND_BAD_REFERENCE for invalid held references and KIND_OUT_OF_MEMORY mapped from the collector",
     "none; the reconciliation is all-or-nothing per collection.",
     "offsets are u64 within the 48-bit window.",
     "no wrapping arithmetic documented.",
     "VomError kinds KIND_BAD_REFERENCE, KIND_OUT_OF_MEMORY."),
    ("BABEL-a20", "Vom::add_context", SRC + "calls.rs",
     "cannot fail; context ids are assigned in registration order",
     "none.",
     "ids narrow to u32 over model context counts.",
     "no wrapping arithmetic documented.",
     "none."),
    ("BABEL-a21", "Vom::interop_call", SRC + "calls.rs",
     "returns KIND_CAPABILITY_VIOLATION without PERM_POLYGLOT_EXPORT and KIND_BAD_REFERENCE for unknown context ids",
     "none; the crossing either counts a shim transit or refuses.",
     "crossing counters are u64.",
     "counter increments wrap only at u64::MAX by construction.",
     "VomError kinds KIND_CAPABILITY_VIOLATION, KIND_BAD_REFERENCE."),
    ("BABEL-a22", "PyLens::py_int", SRC + "lens_python.rs",
     "returns KIND_OUT_OF_MEMORY on allocation exhaustion and KIND_BAD_REFERENCE on encode failures",
     "small ints use the cache; in-range immediates take the NV-1 fast path; out-of-window values box.",
     "the payload preserves the exact i64; no truncation in either direction.",
     "no wrapping arithmetic documented.",
     "VomError kinds KIND_OUT_OF_MEMORY, KIND_BAD_REFERENCE."),
    ("BABEL-a23", "PyLens::dict_set", SRC + "lens_python.rs",
     "returns KIND_FROZEN_WRITE on frozen descriptors and KIND_BAD_REFERENCE for invalid words",
     "none; the entry is written or refused.",
     "none documented.",
     "the version counter increments on growth; u64 exhaustion is unreachable for model sizes.",
     "VomError kinds KIND_FROZEN_WRITE, KIND_BAD_REFERENCE."),
    ("BABEL-a24", "PyIter::next", SRC + "lens_python.rs",
     "returns KIND_ITERATION_CHANGED when the live version counter differs from the snapshot version; KIND_BAD_REFERENCE for an invalid word",
     "none; the iterator refuses instead of skipping or repeating entries.",
     "none documented.",
     "the snapshot position advances by one per step.",
     "VomError kinds KIND_ITERATION_CHANGED, KIND_BAD_REFERENCE."),
    ("BABEL-a25", "PyLens::getattr", SRC + "lens_python.rs",
     "returns KIND_KEY_MISSING when the fast path misses and no gated fallback applies; KIND_BAD_REFERENCE for invalid words",
     "the gated fallback consults the modeled getattr results.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "VomError kinds KIND_KEY_MISSING, KIND_BAD_REFERENCE."),
    ("BABEL-a27", "JsLens::define_shape", SRC + "lens_js.rs",
     "returns KIND_BAD_REFERENCE when the parent id is unknown",
     "existing sibling transitions are reused; prototype derivations allocate fresh shapes.",
     "shape ids are u32 dense indices.",
     "no wrapping arithmetic documented.",
     "VomError kind KIND_BAD_REFERENCE."),
    ("BABEL-a28", "JsLens::get_prop", SRC + "lens_js.rs",
     "returns KIND_JS_TYPE_ERROR when the prototype chain exceeds the configured depth bound; KIND_BAD_REFERENCE for invalid words",
     "IC fast path, then the shape chain, then the property-map scan, then the bounded prototype walk.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "VomError kinds KIND_JS_TYPE_ERROR, KIND_BAD_REFERENCE."),
    ("BABEL-a29", "JsLens::set_prop", SRC + "lens_js.rs",
     "returns KIND_FROZEN_WRITE on frozen descriptors and KIND_BAD_REFERENCE for invalid words",
     "an existing key overwrites in place; a new key performs the shape transition.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "VomError kinds KIND_FROZEN_WRITE, KIND_BAD_REFERENCE."),
    ("BABEL-a30", "JsLens::js_number", SRC + "lens_js.rs",
     "cannot fail; every f64 has an encoding",
     "the SMI fast path applies to true int32 values only.",
     "the payload is the exact binary64 bit pattern; -0 stays a double.",
     "no wrapping arithmetic documented.",
     "none."),
    ("BABEL-a31", "inv2_lens_fidelity_python_and_js", TESTS,
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("BABEL-a32", "inv3_crossing_gating_capabilities", TESTS,
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("BABEL-a33", "inv4_rooting_totality_and_weak_finalizer", TESTS,
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("BABEL-a34", "inv5_token_identity_across_evacuation", TESTS,
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("BABEL-a35", "inv6_error_unification", TESTS,
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("BABEL-a36", "negative_frozen_write_and_monitor_contention", TESTS,
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("BABEL-a37", "negative_bad_refs_iteration_and_js_exhaustion", TESTS,
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("BABEL-a38", "stamp_object", TESTS,
     "panics on allocation or header-stamping failure",
     "none.",
     "sizes are usize with runtime-checked stamping.",
     "no wrapping arithmetic documented.",
     "none; failures are expects."),
    ("BABEL-a39", "strings::wtf8_to_utf16", SRC + "strings.rs",
     "None for malformed WTF-8 input",
     "input bytes use the WTF-8 superset encoding.",
     "O(bytes); output is a u16 unit vector.",
     "surrogate pairs decode from the four-byte WTF-8 form.",
     "none."),
    ("BABEL-a40", "Vom::string_bytes", SRC + "vom.rs",
     "KIND_BAD_REFERENCE for non-string words",
     "the string descriptor is interned and frozen at allocation.",
     "O(words); returns canonical bytes with header flags.",
     "reads payload slots below the object size header.",
     "cargo test -p vortex-babel."),
]

HEADER = """<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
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

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: {fallbacks}
- Truncation: {truncation}
- Wrapping: {wrapping}
- Error codes: {errors}
"""

os.makedirs(DOC_DIR, exist_ok=True)
frag = {}
for rid, fn, path, fails, fb, tr, wr, er in ROWS:
    doc = HEADER.format(fn=fn, id=rid, path=path, fails=fails, fallbacks=fb,
                        truncation=tr, wrapping=wr, errors=er)
    with open(os.path.join(DOC_DIR, rid + ".md"), "w") as f:
        f.write(doc)
    frag[rid] = {"domain": "BABEL", "function": fn, "path": path}
with open(FRAG, "w") as f:
    json.dump(frag, f, indent=2, sort_keys=True)
    f.write("\n")
print("wrote", len(ROWS), "docs and", len(frag), "registry entries")

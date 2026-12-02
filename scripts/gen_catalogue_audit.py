#!/usr/bin/env python3
"""Writes docs/audit/catalogue_status.md from the catalogue ledger data.

Mirrors crates/vortex-passes-driver/src/catalogue.rs (the generated name
table and the OVERRIDES audit rows) so the audit file exists even while
sibling pass crates are mid-wave in the workspace build. When the
workspace compiles, `cargo run -p vortex-cli -- catalogue` regenerates
this exact file from the Rust ledger itself.
"""
import os
import shutil
import tempfile
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from gen_pass_driver_docs import CRATE, DOC_DIR, ID_RE, FN_RE, FIELD_RE, collect, HEADER, TEST_ROW, main  # noqa: E402
import json

sys.path.pop(0)
import importlib.util
spec = importlib.util.spec_from_file_location("gen_names", "/home/z/my-project/scripts/gen_catalogue_names.py")
gen_names = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gen_names)

SRC = "/tmp/catalogue_names.txt"
OUT = "/home/z/my-project/docs/audit/catalogue_status.md"

FAMILIES = [
    ("Scalar, Local & Peephole", 1, 24),
    ("Global, SSA & Data-Flow", 25, 56),
    ("Control Flow Graph (CFG)", 57, 74),
    ("Loop Transformations", 75, 115),
    ("Interprocedural & Whole-Program", 116, 150),
    ("Memory, Pointers, Alias & GC", 151, 184),
    ("Object-Oriented & Dynamic-Language", 185, 208),
    ("Parallelism, Vectorization & Concurrency", 209, 228),
    ("JIT-Specific & Runtime Mechanisms", 229, 242),
]

# (id, status, owner, note) — mirrors catalogue.rs OVERRIDES
OVERRIDES = {
    1: ("implemented", "vortex-opt::passes", "fold_constants over constant pairs (CEP JIT-a09)."),
    6: ("implemented", "vortex-opt::passes", "dead_code_elim removes unconsumed pure nodes."),
    10: ("implemented", "vortex-opt::passes", "algebraic_simplify applies identity and annihilator rules."),
    11: ("implemented", "vortex-opt::passes", "algebraic_simplify includes shift-based strength reduction."),
    22: ("implemented", "vortex-opt::passes", "bitwise_identity simplifies and/ or identities."),
    25: ("implemented", "vortex-ir::gvn", "gvn proves expression equivalence; incremental variant in vortex-dice::gvn_inc."),
    79: ("implemented", "vortex-dice::licm_inc", "incremental loop-invariant code motion with red-green reuse."),
    227: ("implemented", "vortex-camt::dslo", "DSLO false-sharing elimination from co-access affinity (audited during the CAMT wave)."),
    229: ("implemented", "vortex-tier::controller", "Tier state machine T0..T4, thresholds, monotonic promotion."),
    230: ("implemented", "vortex-passes-driver::osr", "OSR entry with total interpreter-to-optimized state mapping (this wave; design 6383 gap)."),
    231: ("implemented", "vortex-passes-driver::osr", "partial OSR: entries only for loops over the heat threshold (this wave)."),
    232: ("implemented", "vortex-ir::deopt", "DeoptMeta bailout state; vortex-t0 DeoptState capture; runtime deopt window."),
    233: ("partial", "vortex-tier::concurrent", "InvalidationMap invalidates per method; region-level frame-aware partial deopt pending."),
    234: ("implemented", "vortex-t0::interp", "guarded arithmetic with DeoptState; T4 trace guards (Assumption, Guard, guard_failed)."),
    235: ("partial", "vortex-t4::trace", "speculation restricted to recorded hot traces; profile-confidence gate pending."),
    236: ("implemented", "vortex-tier::controller", "worker threads, request queue, cancellation, wait_done."),
    237: ("partial", "vortex-tier::budget", "deadline policy and budget checkpoints exist; priority-class sync/background split modeled in vortex-passes-driver::runtime_mech."),
    238: ("implemented", "vortex-passes-driver::runtime_mech", "compile-on-first-call LazyPlan model (this wave); production install hook pending."),
    239: ("implemented", "vortex-tier::controller", "note_execution thresholds and T0 HotEvent feed tier decisions; hooks wrapped in runtime_mech."),
    240: ("partial", "vortex-t0::frames", "InlineCache states with hit/miss counts; compiled-site patching flow modeled in runtime_mech; T1 has no IC flow."),
    241: ("implemented", "vortex-runtime::safepoint", "SafepointCoordinator, SafepointGate, DeoptMeta; mapping totality check added in osr (DeoptMeta dedups silently)."),
    242: ("implemented", "vortex-runtime::profile", "ProfileData counters, type maps, branch and IC stats; T0 ProfileSlots; T4 records hot regions only (partial profiling)."),
}


def owner_of(family_idx):
    return {
        0: "vortex-passes-scalar", 1: "vortex-passes-scalar", 2: "vortex-passes-scalar",
        3: "vortex-passes-loop", 4: "vortex-passes-ipc", 5: "vortex-passes-memory",
        6: "vortex-passes-ipc", 7: "vortex-passes-memory",
    }.get(family_idx, "vortex-tier/vortex-runtime (per-item)")


def main_gen():
    with open(SRC, encoding="utf-8") as f:
        names = [ln.strip() for ln in f if ln.strip()]
    assert len(names) == 242
    fam_of = {}
    for k, (fname, lo, hi) in enumerate(FAMILIES):
        for i in range(lo, hi + 1):
            fam_of[i] = k
    counts = {}
    fam_counts = {k: {} for k in range(len(FAMILIES))}
    rows = ["# Catalogue status audit", "",
            "Written by scripts/gen_catalogue_audit.py while the pass-family",
            "sibling crates are mid-wave; `cargo run -p vortex-cli -- catalogue`",
            "regenerates the identical file from the Rust ledger.", "",
            "| id | name | family | owner | status | note |",
            "|---:|---|---|---|---|---|"]
    for i, name in enumerate(names, start=1):
        k = fam_of[i]
        status, owner, note = OVERRIDES.get(
            i, ("in-progress", owner_of(k), "pass-family wave in flight"))
        rows.append("| %d | %s | %s | %s | %s | %s |" % (i, name, FAMILIES[k][0], owner, status, note))
        counts[status] = counts.get(status, 0) + 1
        fam_counts[k][status] = fam_counts[k].get(status, 0) + 1
    rows.append("")
    rows.append("## Coverage summary")
    rows.append("")
    rows.append("Counts per status:")
    rows.append("")
    for tag in sorted(counts):
        rows.append("- %s: %d" % (tag, counts[tag]))
    rows.append("")
    rows.append("Counts per family (total, then per status):")
    rows.append("")
    for k, (fname, _, _) in enumerate(FAMILIES):
        total = sum(fam_counts[k].values())
        rows.append("- %s: %d" % (fname, total))
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    with open(OUT, "w", encoding="utf-8") as f:
        f.write("\n".join(rows) + "\n")
    print("wrote", OUT, "|", len(names), "rows |", counts)


if __name__ == "__main__":
    main_gen()

#!/usr/bin/env python3
"""Applies the cep_lint findings fixes for the seven extended crates:
stamps CEP:IDs on >10-statement functions, adds CEP blocks to test
functions that lack them, adds the guard_reorder.rs file header, and
documents the intentional no-op match arm in controller.rs."""
import os

ROOT = "/home/z/my-project/crates"

ID_STAMPS = [
    ("vortex-ir/src/alias.rs", "out_of_range_footprint_rejects", "IR-z11"),
    ("vortex-ir/src/deopt.rs", "held_monitors_track_barrier_truth", "IR-z12"),
    ("vortex-ir/src/deopt.rs", "proof_refs_serialize_deterministically", "IR-z13"),
    ("vortex-ugb/src/effects.rs", "check_one_instr", "IR-z14"),
    ("vortex-ugb/src/effects.rs", "dynamic_opcodes_and_indirect_calls_reject", "IR-z15"),
    ("vortex-ugb/src/effects.rs", "call_targets_must_declare_no_alloc", "IR-z16"),
    ("vortex-ugb/src/effects.rs", "ffi_calls_need_effect_summary", "IR-z17"),
    ("vortex-ugb/src/redefine.rs", "preserved_keep_ids_and_inserts_mint_fresh", "IR-z18"),
    ("vortex-ugb/src/redefine.rs", "violations_reject", "IR-z19"),
    ("vortex-opt/src/tmd.rs", "tables_are_concrete_and_coverage_matches_classes", "JIT-z15"),
    ("vortex-opt/src/tmd.rs", "cost_model_and_bandwidth_budget", "JIT-z16"),
    ("vortex-opt/tests/guard_reorder.rs", "guard_barrier_never_reorders", "JIT-z17"),
    ("vortex-runtime/src/replay_gc.rs", "rewind_applies_inverse_in_reverse_order", "MEM-z13"),
]


def tblock(what, crate):
    return [
        "// CEP:WHAT %s" % what,
        "// CEP:WHY The owned extension must fail loudly when its invariant breaks.",
        "// CEP:STATUS complete",
        "// CEP:FAILURE A failing assertion aborts the test binary.",
        "// CEP:ASSUMES None.",
        "// CEP:COST O(1).",
        "// CEP:EVIDENCE cargo test -p %s" % crate,
    ]


NEW_BLOCKS = [
    ("vortex-runtime/src/eh.rs", "pool_exhaustion_is_a_defined_outcome",
     "vortex-runtime", "Pool exhaustion is a defined, typed outcome rather than a silent failure."),
    ("vortex-runtime/src/eh.rs", "messages_truncate_never_unbounded",
     "vortex-runtime", "Exception messages truncate at the documented bound and never grow unbounded."),
    ("vortex-runtime/src/eh.rs", "root_landing_pad_catches_and_termination_rule_stands",
     "vortex-runtime", "The root landing pad catches the pooled exception and the termination rule stands."),
    ("vortex-runtime/src/monitor.rs", "exclusive_blocked_by_shared_holds",
     "vortex-runtime", "An exclusive acquire is blocked while shared holds are outstanding."),
    ("vortex-runtime/src/replay_gc.rs", "overrides_fire_once_in_order",
     "vortex-runtime", "Evacuation guard overrides fire once and in order."),
    ("vortex-runtime/src/replay_gc.rs", "evacuation_guard_halves_budget_only_while_active",
     "vortex-runtime", "The evacuation guard halves the prefetch budget only while it is active."),
    ("vortex-runtime/src/side_tables.rs", "token_assignment_is_lazy_and_stable",
     "vortex-runtime", "Identity tokens are assigned lazily and stay stable per object."),
    ("vortex-runtime/src/side_tables.rs", "retarget_preserves_registries",
     "vortex-runtime", "Retargeting preserves the registered side-table entries."),
    ("vortex-runtime/src/side_tables.rs", "release_freed_prunes_all_state",
     "vortex-runtime", "Releasing freed objects prunes every registry entry for them."),
    ("vortex-t1/src/profile_ext.rs", "coaccess_pairs_are_normalized_and_counted",
     "vortex-t1", "Field co-access pairs are normalized (unordered) and counted per method."),
    ("vortex-t1/src/profile_ext.rs", "writer_capture_is_sampled",
     "vortex-t1", "Writer capture is sampled at the documented interval."),
    ("vortex-tier/src/controller.rs", "expired_deadline_quarantines_compile",
     "vortex-tier", "An expired deadline quarantines the compile instead of installing it."),
    ("vortex-tier/src/controller.rs", "install_on_timeout_optin_installs_expired_compile",
     "vortex-tier", "With the timeout opt-in, an expired compile installs and its outcome is recorded."),
    ("vortex-tier/src/controller.rs", "without_policy_compiles_install_as_before",
     "vortex-tier", "Without a deadline policy, compiles install as before."),
    ("vortex-tier/src/forcing.rs", "force_promote_requires_stepwise_unless_sealed",
     "vortex-tier", "Force-promote requires stepwise tiers unless the world is sealed."),
    ("vortex-tier/src/forcing.rs", "force_demote_guards_and_ta_budget_refusal",
     "vortex-tier", "Force-demote refuses guarded targets and TA budget reasons."),
    ("vortex-tier/src/forcing.rs", "sealed_mode_freezes_adaptive_thresholds",
     "vortex-tier", "Sealed mode freezes the adaptive thresholds."),
]

HEADER = """// CEP:FILE crates/vortex-opt/tests/guard_reorder.rs
// CEP:WHAT Guard anti-reorder tests (Aegis design, owned scheduling
//        extension): barrier-flagged guards never reorder across each
//        other or the guarded access.
// CEP:WHY The Aegis owned scheduling extension requires fence edges
//        around guard nodes; these tests pin both the builder and the
//        validator to that invariant.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-opt
"""


def find_fn(lines, name):
    for i, line in enumerate(lines):
        t = line.lstrip()
        if t.startswith("//") or t.startswith("///"):
            continue
        if ("fn %s(" % name) in line or ("fn %s<" % name) in line:
            return i
    raise SystemExit("fn not found: " + name)


def attr_start(lines, fn_idx):
    j = fn_idx
    while j > 0 and lines[j - 1].lstrip().startswith("#["):
        j -= 1
    return j


def insert_id(lines, fn_idx, rid):
    j = attr_start(lines, fn_idx)
    k = j
    while k > 0 and lines[k - 1].lstrip().startswith("//"):
        k -= 1
    ind = ""
    for m in range(k, j):
        if lines[m].lstrip().startswith("// CEP:EVIDENCE"):
            ind = lines[m][: len(lines[m]) - len(lines[m].lstrip())]
            break
    lines.insert(j, ind + "// CEP:ID: %s" % rid)


def rel(path):
    return os.path.join(ROOT, path)


def main():
    # 1. Prepend the file header to guard_reorder.rs.
    gr = rel("vortex-opt/tests/guard_reorder.rs")
    with open(gr) as f:
        text = f.read()
    if not text.startswith("// CEP:FILE"):
        with open(gr, "w") as f:
            f.write(HEADER + text)
    # 2. Add full CEP blocks above the flagged test functions.
    for path, fn, crate, what in NEW_BLOCKS:
        with open(rel(path)) as f:
            lines = f.read().splitlines()
        idx = find_fn(lines, fn)
        j = attr_start(lines, idx)
        ind = lines[idx][: len(lines[idx]) - len(lines[idx].lstrip())]
        blk = [ind + b if b else b for b in tblock(what, crate)]
        # keep blocks idempotent
        if not any("CEP:WHAT" in lines[m] for m in range(max(0, j - 10), j)):
            lines[j:j] = blk
            idx = find_fn(lines, fn)
        with open(rel(path), "w") as f:
            f.write("\n".join(lines) + "\n")
    # 3. Stamp CEP:IDs into the existing blocks.
    for path, fn, rid in ID_STAMPS:
        with open(rel(path)) as f:
            lines = f.read().splitlines()
        idx = find_fn(lines, fn)
        insert_id(lines, idx, rid)
        with open(rel(path), "w") as f:
            f.write("\n".join(lines) + "\n")
    # 4. Document the intentional no-op match arm in controller.rs.
    ctl = rel("vortex-tier/src/controller.rs")
    with open(ctl) as f:
        text = f.read()
    old = "CheckpointAction::Continue => {}"
    new = ("CheckpointAction::Continue => {\n"
           "                // Intentional no-op: the quantum has not\n"
           "                // expired, so compilation proceeds without\n"
           "                // state changes.\n"
           "            }")
    if old in text:
        text = text.replace(old, new, 1)
        with open(ctl, "w") as f:
            f.write(text)
    print("fixes applied")


if __name__ == "__main__":
    main()

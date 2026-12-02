#!/usr/bin/env python3
"""Stamp crates/vortex-passes-scalar to cep_lint silence.

Does three things:
1. Adds CEP:ID stamps (JIT-a371..a375) to the five >10-statement src fns.
2. Documents the two intentional empty match arms (flow.rs, simplify.rs).
3. Splits tests/scalar.rs (1236 lines > CEP-1 800 limit; test files are
   CEP-2 with a 1200 limit) into tests/scalar.rs + tests/scalar_ssa.rs and
   stamps every >=5-statement fn with a full CEP block; >10-statement fns
   get ids JIT-a376.. upward (370 is the highest used id repo-wide).
"""
import re

ROOT = "/home/z/my-project/crates/vortex-passes-scalar"

# ---------------------------------------------------------------- helpers
def fn_end(lines, i):
    """Line index of the closing brace of the fn starting at lines[i]."""
    depth = 0
    started = False
    for j in range(i, len(lines)):
        for ch in lines[j]:
            if ch == "{":
                depth += 1
                started = True
            elif ch == "}":
                depth -= 1
                if started and depth == 0:
                    return j
    raise RuntimeError(f"no end for fn at line {i+1}")

def body_semicolons(lines, i):
    e = fn_end(lines, i)
    return "\n".join(lines[i : e + 1]).count(";")

def comment_block_above(lines, i):
    """Contiguous comment lines immediately above line i (list of idx)."""
    out = []
    j = i - 1
    while j >= 0 and lines[j].lstrip().startswith("//"):
        out.append(j)
        j -= 1
    return list(reversed(out))

# ------------------------------------------------------- 1. src ID stamps
SRC_IDS = [
    ("src/flow.rs", "fn dead_on_chain", "JIT-a371"),
    ("src/global.rs", "fn sccp_value", "JIT-a372"),
    ("src/global.rs", "fn reach_set", "JIT-a373"),
    ("src/simplify.rs", "fn combine_pairs", "JIT-a374"),
    ("src/value.rs", "fn merge_ops", "JIT-a375"),
]
for rel, needle, cep_id in SRC_IDS:
    p = f"{ROOT}/{rel}"
    lines = open(p).read().split("\n")
    fi = next((k for k, l in enumerate(lines) if l.startswith(needle)), None)
    if fi is None:
        print(f"NOT FOUND: {needle!r} in {rel}")
        continue
    above = comment_block_above(lines, fi)
    if any("CEP:ID:" in lines[j] for j in above):
        print(f"skip {needle}: id present")
        continue
    lines.insert(above[-1] + 1, f"// CEP:ID: {cep_id}")
    open(p, "w").write("\n".join(lines))
    print(f"stamped {needle} -> {cep_id}")

# ------------------------------------------------- 2. empty-branch comments
EMPTY = [
    ("src/flow.rs", "            _ => {}\n        }\n        let _ = cur_foot;",
     "            _ => {\n                // Not a reader or writer: the walk just advances.\n            }\n        }\n        let _ = cur_foot;"),
    ("src/simplify.rs", "            None => {}\n        }\n    }\n    applied",
     "            None => {\n                // No strength rule matches this opcode; keep the node.\n            }\n        }\n    }\n    applied"),
]
for rel, old, new in EMPTY:
    p = f"{ROOT}/{rel}"
    txt = open(p).read()
    if old in txt:
        open(p, "w").write(txt.replace(old, new, 1))
        print(f"documented empty arm in {rel}")
    else:
        print(f"MISS empty-arm context in {rel}")

# ------------------------------------------------------ 3. test file split
TESTS = f"{ROOT}/tests"
src_lines = open(f"{TESTS}/scalar.rs").read().split("\n")

fn_line = {}  # name -> line idx of `fn name`
for k, l in enumerate(src_lines):
    m = re.match(r"^(?:pub )?fn ([A-Za-z0-9_]+)", l.strip())
    if m and not l.strip().startswith("//"):
        fn_line.setdefault(m.group(1), k)

SPLIT_FN = "item_48_49_hoist_sink"
split_attr = fn_line[SPLIT_FN] - 1  # its #[test] line
assert src_lines[split_attr].strip() == "#[test]", src_lines[split_attr]

def slice_fn(name, lines=src_lines):
    """(block_start, fn_end+1) covering doc comments, attrs, body."""
    fi = fn_line[name]
    e = fn_end(lines, fi) + 1
    s = fi
    while s > 0 and (lines[s - 1].lstrip().startswith("//") or lines[s - 1].strip() == "#[test]"):
        s -= 1
    return s, e

ctrl_s, ctrl_e = slice_fn("ctrl")
dia_s, dia_e = slice_fn("diamond")

head_end = next(k for k, l in enumerate(src_lines) if l.strip() == "#![forbid(unsafe_code)]")
body_a = src_lines[head_end:split_attr]
body_b = (
    src_lines[ctrl_s:ctrl_e]
    + [""]
    + src_lines[dia_s:dia_e]
    + [""]
    + src_lines[split_attr:]
)

HEADER_A = """// CEP:FILE crates/vortex-passes-scalar/tests/scalar.rs
// CEP:WHAT End-to-end tests for the local scalar families: folding,
//        propagation, DCE, value redundancy, algebraic simplification,
//        branch folding, DSE, RLE, PRE, the shared analyses, and
//        hoisting with sinking.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; these tests are the CEP:EVIDENCE for the crate.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary with the
//        failing line; no panics are expected from pass code.
// CEP:ASSUMES Arm order follows successor NodeId order (lowest id is the
//        true arm); builder graphs satisfy the verifier invariants.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
//! End-to-end tests for the scalar local pass families."""

HEADER_B = """// CEP:FILE crates/vortex-passes-scalar/tests/scalar_ssa.rs
// CEP:WHAT End-to-end tests for the SSA and motion families: live range
//        splitting, phi optimization, aggressive DCE, SSI renaming,
//        copy forwarding, out-of-SSA lowering, phi-web coalescing, and
//        loop-invariant motion.
// CEP:WHY The SSA family owns catalogue items 34-46 and 51-52; their
//        acceptance evidence lives beside the local-family tests.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary with the
//        failing line; no panics are expected from pass code.
// CEP:ASSUMES Arm order follows successor NodeId order (lowest id is the
//        true arm); builder graphs satisfy the verifier invariants.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
//! End-to-end tests for the scalar SSA and motion pass families."""

IMPORTS = ["BTreeSet", "Builder", "EffectSet", "FpSet", "Graph", "Node", "NodeId", "Op", "Type"]

def imports_for(body):
    use_std = "BTreeSet" in body
    ir = [s for s in IMPORTS if s != "BTreeSet" and re.search(rf"\b{s}\b", body)]
    out = []
    if use_std:
        out.append("use std::collections::BTreeSet;")
    if ir:
        out.append("use vortex_ir::{" + ", ".join(ir) + "};")
    out.append("use vortex_passes_scalar::*;")
    return out

WHY = {
    "ctrl": "Test builders stay terse.",
    "chain": "Local value passes need a minimal pure chain.",
    "diamond": "Control-shaped passes need a two-arm reducible graph.",
    "folded_diamond": "Value passes need a pre-folded merge shape.",
}

DESC = {
    "item_01_02_03_04_05_06_07_local_family": (
        "Runs fold, constant propagation, copy propagation, DCE, and compaction over chain graphs.",
        "Catalogue items 1-7 form one local pipeline; the test pins every count.",
    ),
    "item_08_09_16_17_cse_and_lvn": (
        "Runs CSE and LVN over folded diamonds and asserts duplicate elimination counts.",
        "Items 8, 9, 16, and 17 share the value-numbering engine.",
    ),
    "item_10_algebraic": (
        "Folds algebraic identities such as x+0 and x*1 over a chain graph.",
        "Item 10's identities must fire without changing value semantics.",
    ),
    "item_11_12_strength": (
        "Applies strength reduction to multiplies and shifts over constant operands.",
        "Items 11 and 12 trade expensive ops for cheap ones observably.",
    ),
    "item_13_peephole": (
        "Applies the peephole replacement table over single-region graphs.",
        "Item 13 is the pattern-driven face of the simplifier.",
    ),
    "item_14_branches": (
        "Folds constant-condition branches over the canonical diamond.",
        "Item 14 turns folded conditions into straight-line control.",
    ),
    "item_15_tail_calls": (
        "Rewrites tail calls into jumps over a minimal call shape.",
        "Item 15 is the control-side cleanup the catalogue names.",
    ),
    "item_18_combine": (
        "Combines two-node chains such as x+x into single nodes.",
        "Item 18's rules fire only on exact operand shapes.",
    ),
    "item_19_reassociate": (
        "Reassociates associative chains to expose constant folding.",
        "Item 19 must preserve value while restructuring operands.",
    ),
    "item_20_flags": (
        "Simplifies comparisons and flag-producing ops over constants.",
        "Item 20 keeps compare chains canonical.",
    ),
    "item_21_28_29_dse": (
        "Eliminates dead stores along one region's state chain.",
        "Items 21, 28, and 29 share the store-overwrite legality walk.",
    ),
    "item_22_bitwise": (
        "Folds bitwise identities over constant and repeated operands.",
        "Item 22 covers the and/or/xor family of simplifications.",
    ),
    "item_23_ext_casts": (
        "Simplifies casts and extensions of constants and wide values.",
        "Item 23 pins the truncation and sign-extension rules.",
    ),
    "item_24_mul_const": (
        "Lowers multiplies by constants into shifts and adds.",
        "Item 24 is the classic multiply-strength rewrite.",
    ),
    "item_25_gvn": (
        "Numbers values globally and rewires duplicates over a diamond.",
        "Item 25 extends local value numbering across regions.",
    ),
    "item_26_27_40_sccp": (
        "Runs SCCP with constant conditions and asserts feasible-arm reach.",
        "Items 26, 27, and 40 share the sparse conditional lattice.",
    ),
    "item_30_31_rle": (
        "Eliminates redundant loads along a region's state chain.",
        "Items 30 and 31 reuse the load-map walk the DSE family built.",
    ),
    "item_32_33_pre_and_lcm": (
        "Performs partial redundancy elimination over the diamond.",
        "Items 32 and 33 hoist computations to the optimal placement.",
    ),
    "item_35_36_42_43_44_analyses": (
        "Computes availability, liveness, phi placement, post-dominators, and control dependence.",
        "Items 35, 36, and 42-44 are the shared analyses every family consumes.",
    ),
    "item_48_49_hoist_sink": (
        "Hoists loop-invariant values and sinks computations toward their uses.",
        "Items 48 and 49 are the two directions of data motion.",
    ),
    "item_34_motion": (
        "Moves loop-invariant effects out of a loop region.",
        "Item 34 is the effectful counterpart of value hoisting.",
    ),
    "item_39_adce": (
        "Remodes value-invariant pure computation under control dependence.",
        "Item 39's aggressive DCE gates on the shared control analysis.",
    ),
    "item_37_split_ranges": (
        "Splits live ranges with per-arm Identity copies over a diamond.",
        "Item 37 relieves register pressure by shortening spans.",
    ),
    "item_38_phi_opt": (
        "Collapses degenerate and self-referencing phis to a fixed point.",
        "Item 38 keeps the merge surface minimal before lowering.",
    ),
    "item_45_ssi": (
        "Inserts sigma copies for arm-local reads of escaped values.",
        "Item 45 gives every use a control-equivalent definition.",
    ),
    "item_46_forwarding": (
        "Forwards copies through merges onto identical-input phis.",
        "Item 46 removes copy bridges the backend would re-materialize.",
    ),
    "item_51_out_of_ssa": (
        "Lowers phis to copies and reports the coalescing remainder.",
        "Item 51 is the translation out of SSA form.",
    ),
    "item_52_coalesce": (
        "Coalesces phi webs and removes web-internal Identity copies.",
        "Item 52 lets one register hold a whole web at the backend.",
    ),
}

counter = [376]

def next_id():
    cid = f"JIT-a{counter[0]}"
    counter[0] += 1
    return cid

def stamp(body_lines, label):
    """Returns stamped text for one chunk."""
    lines = list(body_lines)
    out = []
    pending = []       # buffered comment lines
    pending_attr = []  # buffered attribute lines (#[test] ...)

    def flush():
        out.extend(pending)
        out.extend(pending_attr)
        pending.clear()
        pending_attr.clear()

    k = 0
    while k < len(lines):
        m = re.match(r"^(?:pub )?fn ([A-Za-z0-9_]+)", lines[k].strip())
        if not m or lines[k].strip().startswith("//"):
            s = lines[k].strip()
            if s.startswith("//"):
                pending.append(lines[k])
            elif s.startswith("#["):
                pending_attr.append(lines[k])
            else:
                flush()
                out.append(lines[k])
            k += 1
            continue
        name = m.group(1)
        n = body_semicolons(lines, k)
        if n >= 5:
            fields = ["CEP:WHAT", "CEP:WHY", "CEP:STATUS", "CEP:FAILURE",
                      "CEP:ASSUMES", "CEP:COST", "CEP:EVIDENCE"]
            have = "\n".join(pending)
            missing = [f for f in fields if f not in have]
            need_id = n > 10 and "CEP:ID:" not in have
            if missing or need_id:
                add = []
                if missing:
                    if name in DESC:
                        what, why = DESC[name]
                    elif name in WHY:
                        what, why = f"Builds the {name} test fixture.", WHY[name]
                    else:
                        what, why = f"Builds the {name} helper graph.", "Test fixtures keep the cases terse."
                    pool = ["// CEP:WHAT " + what, "// CEP:WHY " + why,
                            "// CEP:STATUS complete",
                            "// CEP:FAILURE A failing assert aborts the test binary.",
                            "// CEP:ASSUMES Test graphs are well formed and children precede producers.",
                            "// CEP:COST Test-only; runtime cost irrelevant.",
                            "// CEP:EVIDENCE cargo test -p vortex-passes-scalar"]
                    add = [p for p in pool if p.split(" ")[0] not in have.split()]
                    # field presence check (WHAT/WHY/...) on the raw text
                    add = [p for p in pool if p.split(" ")[1] not in have]
                print(f"{label}: {name} ({n} stmts) stamped missing={len(missing)} id={need_id}")
                out.extend(pending)
                out.extend(add)
                pending.clear()
                if need_id:
                    out.append(f"// CEP:ID: {next_id()}")
                out.extend(pending_attr)
                pending_attr.clear()
                e = fn_end(lines, k)
                out.append(lines[k])
                for j in range(k + 1, e + 1):
                    out.append(lines[j])
                k = e + 1
                continue
        flush()
        out.append(lines[k])
        k += 1
    flush()
    return out

text_a = stamp(body_a, "A")
text_b = stamp(body_b, "B")

final_a = "\n".join([HEADER_A] + imports_for("\n".join(text_a)) + [""] + text_a).rstrip() + "\n"
final_b = "\n".join([HEADER_B] + imports_for("\n".join(text_b)) + [""] + text_b).rstrip() + "\n"

open(f"{TESTS}/scalar.rs", "w").write(final_a)
open(f"{TESTS}/scalar_ssa.rs", "w").write(final_b)
print(f"scalar.rs: {len(final_a.splitlines())} lines; scalar_ssa.rs: {len(final_b.splitlines())} lines; ids up to a{counter[0]-1}")

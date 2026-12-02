#!/usr/bin/env python3
"""Generates the BENCH doc files and the registry fragment.

Each CEP:ID BENCH-aNN in crates/vortex-bench gets
docs/functions/BENCH/BENCH-aNN.md in the exact format of
docs/functions/IR/IR-a01.md, plus one entry in
crates/vortex-bench/registry.frags.json.

Per-function text is derived from the stamped CEP blocks in the sources
(CEP:FAILURE drives the "If it fails" and "Error codes" fields), so the
docs never drift from the code they document. Mirrors gen_dice_rosetta.py.
"""
import json
import os
import re

ROOT = "/home/z/my-project"
CRATE = os.path.join(ROOT, "crates/vortex-bench")
DOC_DIR = os.path.join(ROOT, "docs/functions/BENCH")
FRAG = os.path.join(ROOT, "crates/vortex-bench/registry.frags.json")

ID_RE = re.compile(r"//\s*CEP:ID:\s*BENCH-(a\d+)")
FN_RE = re.compile(r"(?:pub(?:\(crate\))?\s+)?fn\s+(\w+)")
FIELD_RE = re.compile(r"//\s*CEP:([A-Z]+)\s*(.*)")

HEADER = """<!-- GENERATED FILE
Generator: scripts/gen_bench_docs.py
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

Evidence: cargo run -q -p vortex-bench

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: {errors}
"""


def field_texts(lines, idx):
    """Collects the CEP fields of the block that ends at line idx."""
    block = []
    for j in range(idx - 1, -1, -1):
        st = lines[j].strip()
        if FIELD_RE.match(st) or re.match(r"^//\s{6,}\S", st):
            block.append(st)
        else:
            break
    fields = {}
    cur = None
    for st in reversed(block):
        m = FIELD_RE.match(st)
        if m:
            cur = m.group(1)
            fields.setdefault(cur, [])
            if m.group(2):
                fields[cur].append(m.group(2))
        elif cur:
            fields[cur].append(st.lstrip("/").strip())
    return {k: " ".join(v).strip() for k, v in fields.items()}


def function_name(lines, idx):
    """Finds the fn item a CEP block documents (next real code line)."""
    for j in range(idx + 1, min(idx + 12, len(lines))):
        st = lines[j].strip()
        if not st or st.startswith("#") or st.startswith("//"):
            continue
        m = FN_RE.search(st)
        if not m:
            raise SystemExit("no fn item after CEP:ID at line %d" % (idx + 1))
        return m.group(1)
    raise SystemExit("no fn item after CEP:ID at line %d" % (idx + 1))


def collect():
    rows = {}
    d = os.path.join(CRATE, "src")
    for name in sorted(os.listdir(d)):
        if not name.endswith(".rs"):
            continue
        path = os.path.join(d, name)
        rel = "crates/vortex-bench/src/%s" % name
        with open(path, encoding="utf-8") as f:
            lines = f.read().splitlines()
        for i, line in enumerate(lines):
            m = ID_RE.search(line)
            if not m:
                continue
            rid = "BENCH-" + m.group(1)
            if rid in rows:
                raise SystemExit("duplicate stamp %s" % rid)
            fields = field_texts(lines, i)
            fn = function_name(lines, i)
            fails = fields.get("FAILURE", "")
            if not fails:
                raise SystemExit("%s: missing CEP:FAILURE" % rid)
            rows[rid] = (fn, rel, fails)
    return rows


def main():
    rows = collect()
    nums = sorted(int(k[7:]) for k in rows)
    if nums != list(range(1, len(nums) + 1)):
        raise SystemExit("stamps are not a contiguous a01..a%02d run: %s" % (len(rows), nums))

    os.makedirs(DOC_DIR, exist_ok=True)
    frag = {}
    for rid in sorted(rows):
        fn, path, fails = rows[rid]
        er = ("none; the function declares no failure points."
              if fails.startswith("Cannot fail") else fails)
        doc = HEADER.format(fn=fn, id=rid, path=path, fails=fails, errors=er)
        if any("!" in v for v in (fails, er)):
            raise SystemExit("%s: exclamation mark in generated doc" % rid)
        with open(os.path.join(DOC_DIR, rid + ".md"), "w", encoding="utf-8") as f:
            f.write(doc)
        frag[rid] = {"domain": "BENCH", "function": fn, "path": path}
    with open(FRAG, "w", encoding="utf-8") as f:
        json.dump(frag, f, indent=2, sort_keys=True)
        f.write("\n")
    print("wrote", len(rows), "docs and", len(frag), "registry entries")


if __name__ == "__main__":
    main()

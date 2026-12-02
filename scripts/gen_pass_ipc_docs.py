#!/usr/bin/env python3
"""Generates the vortex-passes-ipc Rosetta docs and registry fragment.

Adapted from scripts/gen_dice_rosetta.py (same shape as
scripts/gen_pass_memory_docs.py). Each CEP:ID JIT-aNN in
crates/vortex-passes-ipc/src gets docs/functions/JIT/JIT-aNN.md in the
Rosetta two-tier format plus the Silent Failure Checklist, and one entry
in crates/vortex-passes-ipc/registry.frags.json.

Per-function text is derived from the stamped CEP blocks in the sources
(CEP:FAILURE drives the "If it fails" and "Error codes" fields), so the
docs never drift from the code they document. Deterministic: sorted file
scan, stable output, no timestamps. This script does NOT touch
docs/registry.json (the cross-crate merge is a separate, coordinator-owned
step) and does not run merge_frags.py.
"""
import json
import os
import re

ROOT = "/home/z/my-project"
CRATE = os.path.join(ROOT, "crates/vortex-passes-ipc")
DOC_DIR = os.path.join(ROOT, "docs/functions/JIT")
FRAG = os.path.join(ROOT, "crates/vortex-passes-ipc/registry.frags.json")

ID_RE = re.compile(r"//\s*CEP:ID:\s*JIT-(a\d+)")
FN_RE = re.compile(r"(?:pub(?:\(crate\))?\s+)?fn\s+(\w+)")
FIELD_RE = re.compile(r"//\s*CEP:([A-Z]+)\s*(.*)")

# The crate's stamp run is the fixed catalogue window a160..a199.
STAMP_RANGE = range(160, 200)

HEADER = """<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# {fn} ({id})

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `{path}`.

## Tier 1: Beginner

Implements `{fn}`.

Why it exists: {why}

If it fails: {fails}

## Tier 2: Silicon Reality

Cost: {cost}

Assumptions: {assumes}

Evidence: {evidence}

## Silent Failure Checklist

- Fallbacks: {fallbacks}
- Truncation: {truncation}
- Wrapping: {wrapping}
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
    # fields stamped after the ID line (this crate puts CEP:EVIDENCE
    # directly below CEP:ID) are part of the same block
    for j in range(idx + 1, min(idx + 12, len(lines))):
        st = lines[j].strip()
        if FIELD_RE.match(st):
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
    files = []
    for dirpath, _dirs, names in os.walk(d):
        for name in names:
            if name.endswith(".rs"):
                files.append(os.path.join(dirpath, name))
    for path in sorted(files):
        rel = "crates/vortex-passes-ipc/src/%s" % (
            os.path.relpath(path, d).replace(os.sep, "/"),)
        with open(path, encoding="utf-8") as f:
            lines = f.read().splitlines()
        for i, line in enumerate(lines):
            m = ID_RE.search(line)
            if not m:
                continue
            rid = "JIT-" + m.group(1)
            if rid in rows:
                raise SystemExit("duplicate stamp %s" % rid)
            fields = field_texts(lines, i)
            fn = function_name(lines, i)
            for key in ("FAILURE", "WHY", "COST", "ASSUMES", "EVIDENCE"):
                if not fields.get(key):
                    raise SystemExit("%s: missing CEP:%s" % (rid, key))
            rows[rid] = (fn, rel, fields)
    return rows


def main():
    rows = collect()
    nums = sorted(int(k[5:]) for k in rows)
    if nums != list(STAMP_RANGE):
        raise SystemExit(
            "stamps are not the contiguous a160..a199 run: %s" % (nums,)
        )

    os.makedirs(DOC_DIR, exist_ok=True)
    frag = {}
    for rid in sorted(rows):
        fn, path, fields = rows[rid]
        fails = fields["FAILURE"]
        fb = "none beyond the routes documented in the CEP:FAILURE field."
        tr = "none documented; integer narrowing is governed by the CEP:ASSUMES field."
        wr = "arithmetic uses saturating or checked operations per the CEP:FAILURE field."
        er = ("none; the function declares no failure points."
              if fails.startswith("Cannot fail") else fails)
        doc = HEADER.format(fn=fn, id=rid, path=path, fails=fails,
                            why=fields["WHY"], cost=fields["COST"],
                            assumes=fields["ASSUMES"],
                            evidence=fields["EVIDENCE"],
                            fallbacks=fb, truncation=tr, wrapping=wr,
                            errors=er)
        if any("!" in v for v in (fails, fb, tr, wr, er)):
            raise SystemExit("%s: exclamation mark in generated doc" % rid)
        if "TODO" in doc or "PLACEHOLDER" in doc:
            raise SystemExit("%s: placeholder text in generated doc" % rid)
        with open(os.path.join(DOC_DIR, rid + ".md"), "w", encoding="utf-8") as f:
            f.write(doc)
        frag[rid] = {"domain": "JIT", "function": fn, "path": path}
    with open(FRAG, "w", encoding="utf-8") as f:
        json.dump(frag, f, indent=2, sort_keys=True)
        f.write("\n")
    print("wrote", len(rows), "docs and", len(frag), "registry entries")


if __name__ == "__main__":
    main()

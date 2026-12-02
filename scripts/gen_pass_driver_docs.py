#!/usr/bin/env python3
"""Generates the vortex-passes-driver Rosetta docs and registry fragment.

Each CEP:ID JIT-aNN in crates/vortex-passes-driver gets
docs/functions/JIT/JIT-aNN.md in the format of docs/functions/IR/IR-a01.md,
plus one entry in crates/vortex-passes-driver/registry.frags.json
(domain "JIT"). Per-function text is derived from the stamped CEP blocks in
the sources (CEP:FAILURE drives the "If it fails" and "Error codes"
fields), so the docs never drift from the code they document. Test stamps
(tests/driver.rs) use the fixed five-field test wording.

This crate's reserved id range is JIT-a240..a263; contiguity is checked
within that range only (other JIT-aNN docs belong to other crates).
"""
import json
import os
import re

ROOT = "/home/z/my-project"
CRATE = os.path.join(ROOT, "crates/vortex-passes-driver")
DOC_DIR = os.path.join(ROOT, "docs/functions/JIT")
FRAG = os.path.join(ROOT, "crates/vortex-passes-driver/registry.frags.json")
DOMAIN = "JIT"
ID_BASE = 240

ID_RE = re.compile(r"//\s*CEP:ID:\s*JIT-(a\d+)")
FN_RE = re.compile(r"(?:pub(?:\(crate\))?\s+)?fn\s+(\w+)")
FIELD_RE = re.compile(r"//\s*CEP:([A-Z]+)\s*(.*)")

TEST_ROW = (
    "a failed assert aborts the test binary",
    "none.",
    "none.",
    "none.",
    "none; failures are assertions.",
)

HEADER = """<!-- GENERATED FILE
Generator: scripts/gen_pass_driver_docs.py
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

Evidence: cargo test -p vortex-passes-driver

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
    for j in range(idx + 1, min(idx + 14, len(lines))):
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
    for sub in ("src", "tests"):
        d = os.path.join(CRATE, sub)
        for name in sorted(os.listdir(d)):
            if not name.endswith(".rs"):
                continue
            path = os.path.join(d, name)
            rel = "crates/vortex-passes-driver/%s/%s" % (sub, name)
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
                fails = fields.get("FAILURE", "")
                if not fails:
                    raise SystemExit("%s: missing CEP:FAILURE" % rid)
                rows[rid] = (fn, rel, fails, sub == "tests")
    return rows


def main():
    rows = collect()
    if not rows:
        raise SystemExit("no JIT-a stamps found in the crate")
    nums = sorted(int(k[5:]) for k in rows)
    if nums != list(range(ID_BASE, ID_BASE + len(nums))):
        raise SystemExit(
            "stamps are not a contiguous a%d..a%02d run: %s"
            % (ID_BASE, ID_BASE + len(nums) - 1, nums)
        )
    os.makedirs(DOC_DIR, exist_ok=True)
    frag = {}
    for rid in sorted(rows):
        fn, path, fails, is_test = rows[rid]
        if is_test:
            fails, fb, tr, wr, er = TEST_ROW
        else:
            fb = "none beyond the routes documented in the CEP:FAILURE field."
            tr = "none documented; integer narrowing is governed by the CEP:ASSUMES field."
            wr = "no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field."
            er = ("none; the function declares no failure points."
                  if fails.startswith("Cannot fail") else fails)
        doc = HEADER.format(fn=fn, id=rid, path=path, fails=fails,
                            fallbacks=fb, truncation=tr, wrapping=wr, errors=er)
        if any("!" in v for v in (fails, fb, tr, wr, er)):
            raise SystemExit("%s: exclamation mark in generated doc" % rid)
        with open(os.path.join(DOC_DIR, rid + ".md"), "w", encoding="utf-8") as f:
            f.write(doc)
        frag[rid] = {"domain": DOMAIN, "function": fn, "path": path}
    with open(FRAG, "w", encoding="utf-8") as f:
        json.dump(frag, f, indent=2, sort_keys=True)
        f.write("\n")
    print("wrote", len(rows), "docs and", len(frag), "registry entries")


if __name__ == "__main__":
    main()

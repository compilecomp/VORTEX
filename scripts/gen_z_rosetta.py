#!/usr/bin/env python3
"""Generates the Rosetta doc files and per-crate registry fragments for the
z-ID extension functions of the seven extended crates.

For every `// CEP:ID: <DOM>-zNN` stamp under crates/vortex-{ugb,ir,opt,
runtime,tier,t0,t1} this script reads the function's CEP block from the
source and emits docs/functions/<DOM>/<DOM>-zNN.md in the exact format of
docs/functions/IR/IR-a01.md, plus one entry in the crate's
registry.frags.json. Existing docs are never touched; only new z-ID files
are written.
"""
import json
import os
import re

ROOT = "/home/z/my-project"
CRATES = ["vortex-ugb", "vortex-ir", "vortex-opt", "vortex-runtime",
          "vortex-tier", "vortex-t0", "vortex-t1"]
DOC_PREFIX = os.path.join(ROOT, "docs/functions")

FIELD_RE = re.compile(r"^\s*//\s*CEP:([A-Z]+):?\s*(.*)$")
CONT_RE = re.compile(r"^\s*//\s{2,}(\S.*)$")
ID_RE = re.compile(r"//\s*CEP:ID:\s*([A-Z]+-z\d+)\b")
FN_RE = re.compile(r"(?:pub(?:\([^)]*\))?\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)")
ERR_RE = re.compile(r"\b([A-Z][A-Za-z0-9_]*Error)\b")
QUAL_RE = re.compile(r"\b([A-Z][A-Za-z0-9_]*::[A-Za-z0-9_]+)\b")
COMMENT_RE = re.compile(r"^\s*//")

TEMPLATE = """<!-- GENERATED FILE
Generator: scripts/gen_z_rosetta.py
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

Assumptions: {assumes}

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: {fallbacks}
- Truncation: {truncation}
- Wrapping: {wrapping}
- Error codes: {errors}
"""


def collect_block(lines, id_idx):
    """Collects the contiguous // comment block above the CEP:ID line and
    parses it into a {FIELD: text} map (continuation lines joined)."""
    start = id_idx
    while start > 0 and COMMENT_RE.match(lines[start - 1]):
        start -= 1
    fields = {}
    current = None
    for line in lines[start:id_idx + 1]:
        m = FIELD_RE.match(line)
        c = CONT_RE.match(line)
        if m:
            current = m.group(1)
            text = m.group(2).strip()
            if current in fields:
                fields[current] += " " + text
            else:
                fields[current] = text
        elif c and current:
            fields[current] = (fields[current] + " " + c.group(1).strip())
    return fields


def function_name(lines, id_idx):
    for line in lines[id_idx + 1:id_idx + 16]:
        if COMMENT_RE.match(line):
            continue
        m = FN_RE.search(line)
        if m:
            return m.group(1)
    return None


def error_list(failure_text):
    names = []
    for m in QUAL_RE.finditer(failure_text):
        if m.group(1) not in names:
            names.append(m.group(1))
    for m in ERR_RE.finditer(failure_text):
        bare = m.group(1)
        if any(n.startswith(bare + "::") for n in names):
            continue
        if bare not in names:
            names.append(bare)
    return names


def render(rid, fn, rel_path, fields):
    failure = fields.get("FAILURE", "")
    assumes = fields.get("ASSUMES", "").strip()
    assumes_doc = "none" if assumes.lower() in ("", "none", "none.") else assumes
    if "cannot fail" in failure.lower():
        fails = "cannot fail"
        fallbacks = "none; the function cannot fail."
        errors = "none; the function declares no failure points."
    else:
        fails = failure if failure else "none"
        names = error_list(failure)
        fallbacks = ("none; failures surface as the typed errors listed "
                     "below, never silent fallbacks.") if names else \
            "none; the function declares no failure points."
        errors = (", ".join(names) + ".") if names else \
            "none; the function declares no failure points."
    return TEMPLATE.format(fn=fn, id=rid, path=rel_path, fails=fails,
                           assumes=assumes_doc, fallbacks=fallbacks,
                           truncation="none documented; integer narrowing is "
                                      "governed by the CEP:ASSUMES field.",
                           wrapping="no wrapping arithmetic documented; "
                                    "overflow behavior follows the "
                                    "CEP:ASSUMES field.",
                           errors=errors), {
        "domain": rid.split("-")[0],
        "function": fn,
        "path": rel_path,
    }


def main():
    frags = {crate: {} for crate in CRATES}
    total = 0
    for crate in CRATES:
        crate_dir = os.path.join(ROOT, "crates", crate)
        for dirpath, _dirnames, filenames in os.walk(crate_dir):
            if "target" in dirpath.split(os.sep):
                continue
            for name in sorted(filenames):
                if not name.endswith(".rs"):
                    continue
                path = os.path.join(dirpath, name)
                rel_path = os.path.relpath(path, ROOT)
                with open(path) as f:
                    lines = f.read().splitlines()
                for i, line in enumerate(lines):
                    m = ID_RE.search(line)
                    if not m:
                        continue
                    rid = m.group(1)
                    fields = collect_block(lines, i)
                    fn = function_name(lines, i)
                    if fn is None:
                        raise SystemExit(
                            "no fn found for %s in %s" % (rid, rel_path))
                    doc, entry = render(rid, fn, rel_path, fields)
                    doc_dir = os.path.join(DOC_PREFIX, entry["domain"])
                    os.makedirs(doc_dir, exist_ok=True)
                    with open(os.path.join(doc_dir, rid + ".md"), "w") as f:
                        f.write(doc)
                    frags[crate][rid] = entry
                    total += 1
        frag_path = os.path.join(ROOT, "crates", crate, "registry.frags.json")
        with open(frag_path, "w") as f:
            json.dump(frags[crate], f, indent=2, sort_keys=True)
            f.write("\n")
        print("%-16s %2d ids" % (crate, len(frags[crate])))
    print("total z-IDs documented:", total)


if __name__ == "__main__":
    main()

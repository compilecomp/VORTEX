#!/usr/bin/env python3
"""Builds docs/registry.json entries for generated Rosetta doc files.

For every docs/functions/<DOM>/<DOM>-xNNN.md file missing from the
registry, parses the doc header (# function (ID)) and its Source: line,
cross-validates against the source tree (the CEP:ID comment must exist
in the named file), then appends the entry. Prints mismatches instead
of writing them.
"""
import json, os, re, sys

ROOT = "/home/z/my-project"
REG = os.path.join(ROOT, "docs/registry.json")
DOCS = os.path.join(ROOT, "docs/functions")

reg = json.load(open(REG))
added, mismatches = 0, []
for dom in sorted(os.listdir(DOCS)):
    ddir = os.path.join(DOCS, dom)
    if not os.path.isdir(ddir):
        continue
    for f in sorted(os.listdir(ddir)):
        m = re.match(rf"{dom}-([a-z])(\d+)\.md$", f)
        if not m:
            continue
        key = f"{dom}-{m.group(1)}{int(m.group(2)):02d}" if m.group(2).isdigit() and len(m.group(2)) <= 2 else f"{dom}-{m.group(1)}{m.group(2)}"
        if key in reg:
            continue
        text = open(os.path.join(ddir, f)).read()
        t = re.search(r"^# (.+?) \(JIT-|^[#] (.+?) \(", text, re.M)
        title = re.search(r"^# ([^#\n]+?) \(", text, re.M)
        src = re.search(r"Source: `([^`]+)`", text)
        if not title or not src:
            mismatches.append((f, "no title or source line"))
            continue
        fn, path = title.group(1).strip(), src.group(1)
        anchor = re.search(rf"^\s*// CEP:ID: {re.escape(key)}\s*$", open(os.path.join(ROOT, path)).read(), re.M) if os.path.exists(os.path.join(ROOT, path)) else None
        if anchor is None:
            mismatches.append((f, f"no CEP:ID anchor in {path}"))
            continue
        reg[key] = {"domain": dom, "function": fn, "path": path}
        added += 1

print("added:", added, "mismatches:", len(mismatches))
for m in mismatches[:20]:
    print("  MISMATCH", m)
if added and not mismatches:
    json.dump(reg, open(REG, "w"), indent=2)
    open(REG, "a").write("\n")
    print("registry written:", len(reg), "entries")

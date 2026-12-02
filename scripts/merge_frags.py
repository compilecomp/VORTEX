#!/usr/bin/env python3
"""Merge per-crate registry.frags.json files into the root docs/registry.json.

The root registry is the single source cep_lint validates against
(DOC-FILE rule: every entry must have docs/functions/<DOM>/<ID>.md and
every stamped CEP:ID must appear here). Per-crate frag files are the
agent-owned inputs; this script is the integrator's merge step.

Existing entries stay unless a frag differs: frags are generated together
with the docs and carry the current source paths (e.g. after test-file
splits), so on a differing duplicate the frag value wins and is reported.
"""
import collections
import glob
import json
import os

ROOT = "/home/z/my-project"
REG_PATH = os.path.join(ROOT, "docs", "registry.json")

with open(REG_PATH) as f:
    registry = json.load(f, object_pairs_hook=collections.OrderedDict)

before = len(registry)
added, updated, conflicts = 0, 0, []
for frag_path in sorted(glob.glob(os.path.join(ROOT, "crates", "*", "registry.frags.json"))):
    crate = frag_path.split("/")[-2]
    with open(frag_path) as f:
        frags = json.load(f)
    for key, value in frags.items():
        if key in registry:
            if registry[key] != value:
                conflicts.append((crate, key))
                registry[key] = value
                updated += 1
            continue
        registry[key] = value
        added += 1

with open(REG_PATH, "w") as f:
    json.dump(registry, f, indent=2)
    f.write("\n")

print(f"added {added}, updated {updated}; {before} -> {len(registry)} entries")
for crate, key in conflicts:
    print(f"UPDATED from frag: {crate} {key}")

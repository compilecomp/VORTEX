#!/usr/bin/env python3
"""Merge per-crate registry.frags.json files into the root docs/registry.json.

The root registry is the single source cep_lint validates against
(DOC-FILE rule: every entry must have docs/functions/<DOM>/<ID>.md and
every stamped CEP:ID must appear here). Per-crate frag files are the
agent-owned inputs; this script is the integrator's merge step.

Existing entries are never overwritten; on a differing duplicate the
conflict is reported and the root entry wins (fix the frag, not here).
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
added, conflicts = 0, []
for frag_path in sorted(glob.glob(os.path.join(ROOT, "crates", "*", "registry.frags.json"))):
    crate = frag_path.split("/")[-2]
    with open(frag_path) as f:
        frags = json.load(f)
    for key, value in frags.items():
        if key in registry:
            if registry[key] != value:
                conflicts.append((crate, key))
            continue
        registry[key] = value
        added += 1

with open(REG_PATH, "w") as f:
    json.dump(registry, f, indent=2)
    f.write("\n")

print(f"added {added}; {before} -> {len(registry)} entries")
for crate, key in conflicts:
    print(f"CONFLICT (root wins): {crate} {key}")

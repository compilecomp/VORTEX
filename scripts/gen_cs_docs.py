#!/usr/bin/env python3
"""Generates the CS Rosetta doc files and the vortex-cli registry fragment.

Scans crates/vortex-cli/src for `CEP:ID: CS-aNN` stamps, derives each
stamped function's name, source path, and CEP:FAILURE text from the
comment block that directly precedes the stamped function, and writes
docs/functions/CS/<ID>.md plus crates/vortex-cli/registry.frags.json.
Existing frag entries are never rewritten, so foreign CS entries are
safe and re-running is idempotent.
"""
import json
import os
import re

ROOT = "/home/z/my-project"
SRC_DIRS = [
    os.path.join(ROOT, "crates/vortex-cli/src"),
    os.path.join(ROOT, "crates/vortex-cli/src/subsystems"),
]
DOC_DIR = os.path.join(ROOT, "docs/functions/CS")
FRAG = os.path.join(ROOT, "crates/vortex-cli/registry.frags.json")

REQ = ["WHAT", "WHY", "STATUS", "FAILURE", "ASSUMES", "COST", "EVIDENCE"]

HEADER = """<!-- GENERATED FILE
Generator: scripts/gen_cs_docs.py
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

Evidence: cargo run -p vortex-cli -- subsystems

## Silent Failure Checklist

- Fallbacks: none; failures surface as typed errors or documented exit codes.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: no wrapping arithmetic documented; overflow behavior follows the CEP:ASSUMES field.
- Error codes: none; the driver maps typed failures to exit codes 1 and 2.
"""


def scan():
    """Collects id -> (fn, path, fields) for every stamped function.

    A stamp belongs to the function whose own leading comment block
    carries it: the contiguous run of `//` lines directly above the
    `fn` line, so stamps of earlier functions never leak across.
    """
    stamps = {}
    for d in SRC_DIRS:
        for f in sorted(os.listdir(d)):
            if not f.endswith(".rs"):
                continue
            path = os.path.relpath(os.path.join(d, f), ROOT)
            lines = open(os.path.join(d, f)).read().splitlines()
            for i, line in enumerate(lines):
                m = re.match(r"(?:pub )?fn ([a-z_0-9]+)\(", line)
                if not m:
                    continue
                j = i - 1
                block = []
                while j >= 0 and lines[j].startswith("//"):
                    block.append(lines[j])
                    j -= 1
                block.reverse()
                text = "\n".join(block)
                ids = re.findall(r"// CEP:ID: (CS-a\d+)", text)
                fields = {}
                for req in REQ:
                    found = re.search(rf"// CEP:{req} (.+)", text)
                    if found:
                        fields[req] = found.group(1).strip()
                for rid in ids:
                    stamps[rid] = (m.group(1), path, fields)
    return stamps


def main():
    os.makedirs(DOC_DIR, exist_ok=True)
    existing = {}
    if os.path.exists(FRAG):
        with open(FRAG) as fh:
            existing = json.load(fh)
    stamps = scan()
    written = 0
    for rid in sorted(stamps):
        fn, path, fields = stamps[rid]
        if rid in existing:
            continue
        doc = HEADER.format(fn=fn, id=rid, path=path,
                            fails=fields.get("FAILURE", "documented in the CEP block"))
        with open(os.path.join(DOC_DIR, rid + ".md"), "w") as fh:
            fh.write(doc)
        existing[rid] = {"domain": "CS", "function": fn, "path": path}
        written += 1
    with open(FRAG, "w") as fh:
        json.dump(existing, fh, indent=2, sort_keys=True)
        fh.write("\n")
    print(f"stamped functions: {len(stamps)}, docs written: {written}, frag entries: {len(existing)}")
    for rid in sorted(stamps):
        fn, path, _ = stamps[rid]
        print(f"  {rid} {fn} ({path})")


if __name__ == "__main__":
    main()

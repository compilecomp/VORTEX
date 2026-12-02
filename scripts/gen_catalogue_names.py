#!/usr/bin/env python3
"""Generates the catalogue name table for vortex-passes-driver.

Reads the 242 catalogue names (one per line, line N = item N) and emits
crates/vortex-passes-driver/src/catalogue_names.rs as a generated Rust
module with a fixed-size `NAMES` table. Generated so the ledger names can
never drift from the source list through manual transcription.
"""
import os

SRC = "/tmp/catalogue_names.txt"
OUT = "/home/z/my-project/crates/vortex-passes-driver/src/catalogue_names.rs"

HEADER = """// CEP:FILE crates/vortex-passes-driver/src/catalogue_names.rs
// CEP:WHAT Generated catalogue name table: item N of the design catalogue
//        at NAMES[N - 1], exactly the 242 lines of the catalogue list.
// CEP:WHY Machine generation keeps the ledger names identical to the source
//        list; manual transcription would drift.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the table is constant data.
// CEP:ASSUMES The source list has exactly 242 lines.
// CEP:COST O(1) at runtime; static data.
// CEP:EVIDENCE cargo test -p vortex-passes-driver
// GENERATED FILE -- generator: scripts/gen_catalogue_names.py. Do not edit.
//! Catalogue name table (generated).

"""


def rust_str(s: str) -> str:
    out = s.replace("\\", "\\\\").replace('"', '\\"')
    return '"' + out + '"'


def main() -> None:
    with open(SRC, encoding="utf-8") as f:
        names = [ln.rstrip("\n") for ln in f]
    names = [n for n in names if n.strip()]
    if len(names) != 242:
        raise SystemExit("expected 242 names, got %d" % len(names))
    lines = [HEADER]
    lines.append("/// The catalogue name of item N, at index N - 1.\n")
    lines.append("pub const NAMES: [&str; 242] = [\n")
    for i, n in enumerate(names):
        lines.append("    %s, // %d\n" % (rust_str(n), i + 1))
    lines.append("];\n")
    with open(OUT, "w", encoding="utf-8") as f:
        f.write("".join(lines))
    print("wrote", OUT, "with", len(names), "names")


if __name__ == "__main__":
    main()

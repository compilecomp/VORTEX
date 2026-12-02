#!/usr/bin/env python3
"""One-shot CEP:ID renumbering for crates/vortex-bench after the GC bench removal.

dice a08-a10 shift down to a07-a09, phoenix a11 -> a10, dualis a12 -> a11,
and the four module run() drivers gain a12-a15 so the stamp set stays the
contiguous run BENCH-a01..BENCH-a15.
"""
import re

ROOT = "/home/z/my-project/crates/vortex-bench/src/"

# (file, old, new) applied in order.
RENUMBER = [
    ("dice.rs", "BENCH-a08", "BENCH-a07"),
    ("dice.rs", "BENCH-a09", "BENCH-a08"),
    ("dice.rs", "BENCH-a10", "BENCH-a09"),
    ("phoenix.rs", "BENCH-a11", "BENCH-a10"),
    ("dualis.rs", "BENCH-a12", "BENCH-a11"),
]

# (file, id) inserting the stamp before the run() driver's CEP block.
INSERT = [
    ("t0.rs", "BENCH-a12"),
    ("opt.rs", "BENCH-a13"),
    ("camt.rs", "BENCH-a14"),
    ("kernelis.rs", "BENCH-a15"),
]


def main():
    for name, old, new in RENUMBER:
        path = ROOT + name
        with open(path, encoding="utf-8") as f:
            text = f.read()
        assert old in text, name + ": missing " + old
        text = text.replace(old, new, 1)
        with open(path, "w", encoding="utf-8") as f:
            f.write(text)
    for name, rid in INSERT:
        path = ROOT + name
        with open(path, encoding="utf-8") as f:
            lines = f.read().splitlines()
        idx = next(i for i, l in enumerate(lines) if l.startswith("pub fn run("))
        # Walk back over the blank line to the end of the CEP block.
        while lines[idx - 1].strip() == "":
            idx -= 1
        lines.insert(idx, "// CEP:ID: " + rid)
        with open(path, "w", encoding="utf-8") as f:
            f.write("\n".join(lines) + "\n")
    all_stamps = []
    for name in sorted(__import__("os").listdir(ROOT)):
        if name.endswith(".rs"):
            with open(ROOT + name, encoding="utf-8") as f:
                all_stamps += re.findall(r"BENCH-a(\d+)", f.read())
    nums = sorted(int(n) for n in all_stamps)
    assert nums == list(range(1, len(nums) + 1)), "stamps not contiguous: %s" % nums
    print("stamps contiguous: BENCH-a01..BENCH-a%02d" % len(nums))


if __name__ == "__main__":
    main()

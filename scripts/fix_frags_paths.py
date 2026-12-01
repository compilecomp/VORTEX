#!/usr/bin/env python3
"""Update registry.frags.json path fields and doc Source lines after the
test-file splits (camt negatives/pipeline, phoenix negatives)."""
import json

ROOT = "/home/z/my-project"

CAMT_NEG = [f"CAMT-a{i}" for i in range(31, 38)]
CAMT_PIPE = ["CAMT-a38", "CAMT-a39"]
PHOENIX_NEG = [f"PHOENIX-a{i}" for i in range(17, 21)]


def patch_frags(rel, updates):
    path = f"{ROOT}/{rel}"
    with open(path) as f:
        data = json.load(f)
    for id_, new_path in updates.items():
        assert id_ in data, f"{id_} missing in {rel}"
        data[id_]["path"] = new_path
    with open(path, "w") as f:
        json.dump(data, f, indent=2)
        f.write("\n")
    print(f"patched {rel}: {len(updates)} entries")


def patch_doc(id_, new_src):
    path = f"{ROOT}/docs/functions/{id_.split('-')[0]}/{id_}.md"
    with open(path) as f:
        text = f.read()
    old_camt = "Source: `crates/vortex-camt/tests/camt.rs`."
    old_phx = "Source: `crates/vortex-phoenix/tests/phoenix.rs`."
    old = old_camt if id_.startswith("CAMT") else old_phx
    assert old in text, f"{id_}: old source line not found"
    text = text.replace(old, f"Source: `{new_src}`.")
    with open(path, "w") as f:
        f.write(text)
    print(f"patched {id_}.md")


def main():
    camt_updates = {k: "crates/vortex-camt/tests/camt_negatives.rs" for k in CAMT_NEG}
    camt_updates.update(
        {k: "crates/vortex-camt/tests/camt_pipeline.rs" for k in CAMT_PIPE}
    )
    patch_frags("crates/vortex-camt/registry.frags.json", camt_updates)
    for id_ in CAMT_NEG:
        patch_doc(id_, "crates/vortex-camt/tests/camt_negatives.rs")
    for id_ in CAMT_PIPE:
        patch_doc(id_, "crates/vortex-camt/tests/camt_pipeline.rs")
    phx_updates = {
        k: "crates/vortex-phoenix/tests/phoenix_negative.rs" for k in PHOENIX_NEG
    }
    patch_frags("crates/vortex-phoenix/registry.frags.json", phx_updates)
    for id_ in PHOENIX_NEG:
        patch_doc(id_, "crates/vortex-phoenix/tests/phoenix_negative.rs")


if __name__ == "__main__":
    main()

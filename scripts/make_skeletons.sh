#!/bin/bash
# Create minimal compilable skeletons for the 8 Part IV subsystem crates.
# Builders fill these in; root Cargo.toml members are added separately.
set -e
cd /home/z/my-project

for spec in "dice:DICE:Differential and Incremental Compilation (red-green evaluator over persistent ET-SoN graphs)" \
            "camt:CAMT:Cache-Aware Memory Transformation (GSC, SPP, DSLO)" \
            "dualis:DUALIS:AOT/JIT Duality (single-binary AOT image + lazy JIT, Speculation Ledger)" \
            "kernelis:KERNELIS:Embeddable JIT Interface (C-ABI env_create/compile/execute, bounded budgets)" \
            "aegis:AEGIS:Check Elimination (proven + speculative check removal at ET-SoN level)" \
            "chronon:CHRONON:Deterministic Execution Replay (semantic and bit-exact replay, undo log)" \
            "babel:BABEL:Polyglot Shared Heap (VOM object model, per-language lenses, token identity)" \
            "phoenix:PHOENIX:Live Hot Code Swapping (versioned dispatch, natural-exit migration)"; do
  name="${spec%%:*}"; rest="${spec#*:}"; dom="${rest%%:*}"; desc="${rest#*:}"
  dir="crates/vortex-$name"
  mkdir -p "$dir/src"
  cat > "$dir/Cargo.toml" <<EOF2
[package]
name = "vortex-$name"
version.workspace = true
edition.workspace = true
license.workspace = true
repository.workspace = true
description = "$desc"

[lints]
workspace = true
EOF2
  cat > "$dir/src/lib.rs" <<EOF3
// CEP:FILE crates/vortex-$name/src/lib.rs
// CEP:WHAT $desc
// CEP:WHY Part IV subsystem implementation (design.md, this set).
// CEP:CLASS CEP-1
// CEP:STATUS stub
// CEP:FAILURE none
// CEP:ASSUMES none
// CEP:COST n/a until implemented
// CEP:EVIDENCE cargo build -p vortex-$name
//! VORTEX $name subsystem.
//!
//! Skeleton crate: implementation is landing in the working tree and this
//! header will be updated by the implementing change.
#![forbid(unsafe_code)]
#![warn(missing_docs)]
EOF3
done

# Verification-log script home stays tracked; keep local-only paths ignored.
sed -i '/^scripts\/$/d' .git/info/exclude
mkdir -p scripts/verification

echo "skeletons created:"
ls -d crates/vortex-* | sort

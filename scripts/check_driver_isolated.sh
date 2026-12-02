#!/usr/bin/env bash
# Sync the passes-driver sources into the isolated check crate (only
# vortex-ir and vortex-opt as deps) and run cargo check + tests there.
# Lets this crate's code be validated while sibling pass crates are
# mid-wave in the shared workspace.
set -uo pipefail
ROOT=/home/z/my-project
CHK=$ROOT/scripts/drvcheck
mkdir -p "$CHK/src" "$CHK/tests"
if [ ! -f "$CHK/Cargo.toml" ]; then
cat > "$CHK/Cargo.toml" <<'EOF'
[workspace]

[package]
name = "drvcheck"
version = "0.1.0"
edition = "2021"

[lints.rust]
unsafe_code = "forbid"
missing_docs = "warn"

[dependencies]
vortex-ir = { path = "../../crates/vortex-ir" }
vortex-opt = { path = "../../crates/vortex-opt" }
EOF
fi
cp "$ROOT/crates/vortex-passes-driver/src/lib.rs" "$CHK/src/lib.rs"
for f in catalogue catalogue_names runtime_mech osr pipeline; do
  cp "$ROOT/crates/vortex-passes-driver/src/$f.rs" "$CHK/src/$f.rs"
done
cp "$ROOT/crates/vortex-passes-driver/tests/driver.rs" "$CHK/tests/driver.rs"
sed -i 's/^use vortex_passes_driver::/use drvcheck::/' "$CHK/tests/driver.rs"
cd "$CHK" || exit 1
source "$ROOT/.toolchain/env.sh"
cargo test "$@"

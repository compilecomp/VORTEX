#!/usr/bin/env bash
# Create skeleton crates for the catalogue pass wave (run once).
set -euo pipefail
cd /home/z/my-project

IR_NAME=$(grep -m1 '^name' crates/vortex-ir/Cargo.toml | awk '{print $3}')
OPT_NAME=$(grep -m1 '^name' crates/vortex-opt/Cargo.toml | awk '{print $3}')
echo "ir=$IR_NAME opt=$OPT_NAME"

for c in scalar loop ipc memory; do
  d=crates/vortex-passes-$c
  mkdir -p "$d/src" "$d/tests"
  cat > "$d/Cargo.toml" <<EOF
[package]
name = "vortex-passes-$c"
version = "0.1.0"
edition = "2021"

[dependencies]
$IR_NAME = { path = "../vortex-ir" }
$OPT_NAME = { path = "../vortex-opt" }
EOF
  if [ ! -s "$d/src/lib.rs" ]; then
    printf '// CEP:FILE vortex-passes-%s — catalogue pass family crate.\n// CEP:WHAT Hosts the catalogue optimization family implemented against the Machine IR Graph.\n// CEP:WHY Part II requires every catalogue item to exist as a real, tested pass with an owning module.\n// CEP:STATUS in-progress\n' "$c" > "$d/src/lib.rs"
  fi
done

d=crates/vortex-passes-driver
mkdir -p "$d/src" "$d/tests"
{
  echo '[package]'
  echo 'name = "vortex-passes-driver"'
  echo 'version = "0.1.0"'
  echo 'edition = "2021"'
  echo ''
  echo '[dependencies]'
  echo "$IR_NAME = { path = \"../vortex-ir\" }"
  echo "$OPT_NAME = { path = \"../vortex-opt\" }"
  for c in scalar loop ipc memory; do
    echo "vortex-passes-$c = { path = \"../vortex-passes-$c\" }"
  done
} > "$d/Cargo.toml"
if [ ! -s "$d/src/lib.rs" ]; then
  printf '// CEP:FILE vortex-passes-driver — catalogue pipeline driver.\n// CEP:WHAT Orders every catalogue pass family into one auditable pipeline with per-pass stats.\n// CEP:WHY The catalogue must run as a single pipeline from the CLI and report per-pass effects.\n// CEP:STATUS in-progress\n' > "$d/src/lib.rs"
fi

python3 - <<'EOF'
import re
p = 'Cargo.toml'
s = open(p).read()
new = ['vortex-passes-scalar', 'vortex-passes-loop', 'vortex-passes-ipc',
       'vortex-passes-memory', 'vortex-passes-driver']
add = [n for n in new if f'crates/{n}' not in s]
if add:
    s = re.sub(r'(members\s*=\s*\[)', r'\1', s)
    # append after the first member entry line
    lines = s.split('\n')
    out = []
    done = False
    for ln in lines:
        out.append(ln)
        if not done and re.match(r'\s*"crates/', ln):
            for n in add:
                out.append(f'    "crates/{n}",')
            done = True
    open(p, 'w').write('\n'.join(out))
    print('members added:', add)
else:
    print('members already present')
EOF

source .toolchain/env.sh
cargo metadata --no-deps --format-version 1 > /tmp/meta.json 2>/tmp/meta.err && echo "workspace_parses=OK" || tail -3 /tmp/meta.err

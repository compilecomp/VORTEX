#!/bin/bash
# Install a minimal Rust toolchain into /home/z/my-project/.toolchain
# (task assumes this location; it did not exist in this sandbox).
set -e
BASE=/home/z/my-project/.toolchain
mkdir -p "$BASE"
mkdir -p /tmp/toolchain-dl
curl -sS --max-time 300 -o /tmp/toolchain-dl/rustup-init \
  https://static.rust-lang.org/rustup/dist/x86_64-unknown-linux-gnu/rustup-init
chmod +x /tmp/toolchain-dl/rustup-init
export RUSTUP_HOME="$BASE/rustup"
export CARGO_HOME="$BASE/cargo"
/tmp/toolchain-dl/rustup-init -y --profile minimal --default-toolchain stable --no-modify-path
cat > "$BASE/env.sh" <<'EOF'
export RUSTUP_HOME=/home/z/my-project/.toolchain/rustup
export CARGO_HOME=/home/z/my-project/.toolchain/cargo
export PATH="/home/z/my-project/.toolchain/cargo/bin:$PATH"
EOF
"$BASE/cargo/bin/cargo" --version
"$BASE/cargo/bin/rustc" --version
echo "TOOLCHAIN SETUP DONE"

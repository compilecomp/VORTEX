#!/usr/bin/env bash
# Workspace-level verification for the vortex-passes-driver wave.
# Retries while sibling pass crates are mid-flight, runs the CLI
# catalogue subcommand, and tees everything to the download log.
set -u
ROOT=/home/z/my-project
LOG=$ROOT/download/vortex_pass_driver_wave_verification.txt
: > "$LOG"
source "$ROOT/.toolchain/env.sh"
cd "$ROOT"

echo "== workspace: cargo test -p vortex-passes-driver ==" | tee -a "$LOG"
for i in 1 2 3; do
  if cargo test -p vortex-passes-driver 2>&1 | tail -25 >> "$LOG.tmp"; then :; fi
  if grep -q "test result: ok" "$LOG.tmp" && ! grep -q "^error" "$LOG.tmp"; then
    cat "$LOG.tmp" >> "$LOG"; rm -f "$LOG.tmp"; echo "driver workspace test: OK (attempt $i)" | tee -a "$LOG"; break
  fi
  cat "$LOG.tmp" >> "$LOG"; rm -f "$LOG.tmp"
  echo "attempt $i failed (sibling crates may be mid-wave); retrying after 45s" | tee -a "$LOG"
  sleep 45
done

echo "== workspace: cargo test -p vortex-cli ==" | tee -a "$LOG"
for i in 1 2 3; do
  cargo test -p vortex-cli 2>&1 | tail -15 > "$LOG.tmp" || true
  if grep -q "test result: ok" "$LOG.tmp" && ! grep -q "^error" "$LOG.tmp"; then
    cat "$LOG.tmp" >> "$LOG"; rm -f "$LOG.tmp"; echo "cli workspace test: OK (attempt $i)" | tee -a "$LOG"; break
  fi
  cat "$LOG.tmp" >> "$LOG"; rm -f "$LOG.tmp"
  echo "attempt $i failed (sibling crates may be mid-wave); retrying after 45s" | tee -a "$LOG"
  sleep 45
done

echo "== CLI: cargo run -q -p vortex-cli -- catalogue (head/tail) ==" | tee -a "$LOG"
cargo run -q -p vortex-cli -- catalogue > /tmp/catalogue_out.txt 2>> "$LOG" || echo "catalogue run failed" | tee -a "$LOG"
head -4 /tmp/catalogue_out.txt | tee -a "$LOG"
echo "  ..." | tee -a "$LOG"
grep -A 8 "== totals ==" /tmp/catalogue_out.txt | head -10 | tee -a "$LOG"
tail -2 /tmp/catalogue_out.txt | tee -a "$LOG"
echo "== report file ==" | tee -a "$LOG"
ls -l "$ROOT/docs/audit/catalogue_status.md" 2>&1 | tee -a "$LOG"
head -8 "$ROOT/docs/audit/catalogue_status.md" 2>&1 | tee -a "$LOG"
grep -c "^|" "$ROOT/docs/audit/catalogue_status.md" 2>&1 | tee -a "$LOG"
echo "== done ==" | tee -a "$LOG"
wc -l "$LOG"

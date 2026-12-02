#!/usr/bin/env bash
# CEP:FILE scripts/bench/run_bench.sh
# CEP:WHAT Deterministic benchmark driver: builds all kernel binaries and
#         the getrusage wrapper, runs VORTEX capability probes, then the
#         full suite (1 warmup + 5 timed runs, sequential) writing one CSV
#         row per run, and finally invokes make_outputs.py.
# CEP:WHY Law 4: every reported figure must come from a run executed in
#         this session; the CSV is the raw evidence archive.
# CEP:CLASS CEP-2
# CEP:STATUS complete
# CEP:FAILURE A kernel run that exits nonzero or times out is recorded as
#         status=error/timeout with 5 not_run rows; the suite continues.
# CEP:ASSUMES Toolchain at .toolchain; gcc/rustc/python3 present; runs are
#         sequential on the shared container.
# CEP:COST O(suite wall time).
# CEP:EVIDENCE docs/audit/benchmark_raw.json
set -u
cd /home/z/my-project
source /home/z/my-project/.toolchain/env.sh
B=/home/z/my-project/scripts/bench
K=$B/kernels
OUT=$B/results
mkdir -p "$OUT" /home/z/my-project/docs/audit
RUN=/home/z/my-project/target/release/vortex_kernel_bench
LUA=/home/z/my-project/.toolchain/extra/bin/lua
LJ=/home/z/my-project/.toolchain/extra/bin/luajit
RB=/home/z/my-project/.toolchain/extra/bin/ruby
CSV=$OUT/benchmark.csv
PROBES=$OUT/probes.txt
EXE=$OUT/kernels_c
RS=$OUT/kernels_rs
TIME_RSS=$OUT/time_rss

echo "== build ==" >&2
gcc -O2 -o "$EXE" "$K/kernels.c" -lm || exit 3
rustc -O --edition 2021 -o "$RS" "$K/kernels.rs" || exit 3
gcc -O2 -o "$TIME_RSS" "$B/time_rss.c" || exit 3

echo "lang,kernel,run,wall_ns,rss_kb,checksum,status" > "$CSV"
: > "$PROBES"

{
  echo "== env =="
  date -u +"%Y-%m-%dT%H:%M:%SZ"
  uname -a
  nproc
  grep -m1 "model name" /proc/cpuinfo || true
  gcc --version | head -1
  rustc --version
  python3 --version
  "$LUA" -v
  "$LJ" -v
  "$RB" -v
  echo "== probes =="
  echo "--- fp_probe t0"; "$RUN" fp_probe t0 2>&1
  echo "--- fp_probe t1"; "$RUN" fp_probe t1 2>&1
  echo "--- array_probe t0"; "$RUN" array_probe t0 2>&1; echo "exit=$?"
  echo "--- array_probe t1"; "$RUN" array_probe t1 2>&1; echo "exit=$?"
  for kk in 1024 3072 8192 12288 16384 32768; do
    echo "--- heap_probe k=$kk t0"; timeout 120 "$RUN" heap_probe t0 "$kk" 2>&1; echo "exit=$?"
    echo "--- heap_probe k=$kk t1"; timeout 120 "$RUN" heap_probe t1 "$kk" 2>&1; echo "exit=$?"
  done
} >> "$PROBES" 2>&1

# run_ext LANG CMD_PREFIX... KERNEL TIMEOUT
run_ext() {
  local lang="$1"; shift
  local kern="$1"; shift
  local to="$1"; shift
  # remaining args are the command
  local out ck wall rss code st
  out=$(timeout "$to" "$TIME_RSS" "$@" "$kern" 2>"/dev/null")
  st=$?
  wall=$(printf '%s' "$out" | cut -f1)
  rss=$(printf '%s' "$out" | cut -f2)
  code=$(printf '%s' "$out" | cut -f3)
  ck=$(timeout 60 "$@" "$kern" 2>/dev/null | head -1)
  if [ "$st" -ne 0 ] || [ "$code" != "0" ]; then
    local why=error; [ "$st" -eq 124 ] && why=timeout
    echo "$lang,$kern,warmup,$wall,$rss,,$why" >> "$CSV"
    for r in 1 2 3 4 5; do echo "$lang,$kern,$r,0,0,,not_run" >> "$CSV"; done
    return 0
  fi
  echo "$lang,$kern,warmup,$wall,$rss,$ck,ok" >> "$CSV"
  for r in 1 2 3 4 5; do
    out=$("$TIME_RSS" timeout "$to" "$@" "$kern" 2>/dev/null)
    wall=$(printf '%s' "$out" | cut -f1)
    rss=$(printf '%s' "$out" | cut -f2)
    code=$(printf '%s' "$out" | cut -f3)
    ck=$(timeout 60 "$@" "$kern" 2>/dev/null | head -1)
    if [ "$code" != "0" ]; then
      echo "$lang,$kern,$r,$wall,$rss,,$( [ "$code" = "124" ] && echo timeout || echo error )" >> "$CSV"
    else
      echo "$lang,$kern,$r,$wall,$rss,$ck,ok" >> "$CSV"
    fi
  done
  return 0
}

# run_vortex KERNEL TIER TIMEOUT [norw]
# The optional 4th argument "norw" runs with VORTEX_DISABLE_REWRITER=1
# (the documented A/B hook in vortex-t0/src/rewrite.rs) and records the
# rows under lang=vortex-<tier>-norw.
run_vortex() {
  local kern="$1"; local tier="$2"; local to="$3"
  local label="vortex-$tier"
  local pfx=()
  if [ "${4:-}" = "norw" ]; then label="vortex-$tier-norw"; pfx=(env VORTEX_DISABLE_REWRITER=1); fi
  local out wall rss code ck st
  out=$(timeout "$to" "$TIME_RSS" "${pfx[@]}" "$RUN" "$kern" "$tier" 2>/dev/null)
  st=$?
  wall=$(printf '%s' "$out" | cut -f1)
  rss=$(printf '%s' "$out" | cut -f2)
  code=$(printf '%s' "$out" | cut -f3)
  ck=$(timeout "$to" "${pfx[@]}" "$RUN" "$kern" "$tier" 2>/dev/null | head -1 | cut -d' ' -f1)
  if [ "$st" -ne 0 ] || [ -z "$code" ] || [ "$code" != "0" ]; then
    local why=error; [ "$st" -eq 124 ] && why=timeout
    echo "$label,$kern,warmup,$wall,$rss,,$why" >> "$CSV"
    for r in 1 2 3 4 5; do echo "$label,$kern,$r,0,0,,not_run" >> "$CSV"; done
    return 0
  fi
  echo "$label,$kern,warmup,$wall,$rss,$ck,ok" >> "$CSV"
  for r in 1 2 3 4 5; do
    out=$("$TIME_RSS" timeout "$to" "${pfx[@]}" "$RUN" "$kern" "$tier" 2>/dev/null)
    wall=$(printf '%s' "$out" | cut -f1)
    rss=$(printf '%s' "$out" | cut -f2)
    code=$(printf '%s' "$out" | cut -f3)
    ck=$(timeout "$to" "${pfx[@]}" "$RUN" "$kern" "$tier" 2>/dev/null | head -1 | cut -d' ' -f1)
    if [ "$code" != "0" ]; then
      echo "$label,$kern,$r,$wall,$rss,,$( [ "$code" = "124" ] && echo timeout || echo error )" >> "$CSV"
    else
      echo "$label,$kern,$r,$wall,$rss,$ck,ok" >> "$CSV"
    fi
  done
  return 0
}

not_run_rows() {
  local lang="$1"; shift
  for kern in "$@"; do
    echo "$lang,$kern,warmup,0,0,,not_run" >> "$CSV"
    for r in 1 2 3 4 5; do echo "$lang,$kern,$r,0,0,,not_run" >> "$CSV"; done
  done
}

echo "== external languages ==" >&2
for kern in fib sum sumvar parse poly_mono poly_bi poly_mega; do
  run_ext c       "$kern" 300 "$EXE"
  run_ext rust    "$kern" 300 "$RS"
  run_ext python  "$kern" 600 python3 "$K/kernels.py"
  run_ext lua     "$kern" 300 "$LUA" "$K/kernels.lua"
  run_ext luajit  "$kern" 300 "$LJ" "$K/kernels.lua"
  run_ext ruby    "$kern" 600 "$RB" "$K/kernels.rb"
done
for kern in mandel; do
  run_ext c       "$kern" 300 "$EXE"
  run_ext rust    "$kern" 300 "$RS"
  run_ext python  "$kern" 600 python3 "$K/kernels.py"
  run_ext lua     "$kern" 300 "$LUA" "$K/kernels.lua"
  run_ext luajit  "$kern" 300 "$LJ" "$K/kernels.lua"
  run_ext ruby    "$kern" 600 "$RB" "$K/kernels.rb"
done
run_ext c       nbody  600 "$EXE"
run_ext rust    nbody  600 "$RS"
run_ext python  nbody  900 python3 "$K/kernels.py"
run_ext lua     nbody  600 "$LUA" "$K/kernels.lua"
run_ext luajit  nbody  600 "$LJ" "$K/kernels.lua"
run_ext ruby    nbody  900 "$RB" "$K/kernels.rb"
run_ext c       matmul 300 "$EXE"
run_ext rust    matmul 300 "$RS"
run_ext python  matmul 600 python3 "$K/kernels.py"
run_ext lua     matmul 300 "$LUA" "$K/kernels.lua"
run_ext luajit  matmul 300 "$LJ" "$K/kernels.lua"
run_ext ruby    matmul 600 "$RB" "$K/kernels.rb"

echo "== vortex ==" >&2
run_vortex fib    t0 600
run_vortex fib    t1 300
run_vortex sum    t0 120
run_vortex sum    t1 120
run_vortex sumvar t0 900
run_vortex sumvar t1 300
run_vortex parse  t0 120
run_vortex parse  t1 600
not_run_rows vortex-t0 mandel nbody matmul poly_mono poly_bi poly_mega
not_run_rows vortex-t1 mandel nbody matmul poly_mono poly_bi poly_mega

echo "== vortex t0 no-rewriter A/B ==" >&2
run_vortex fib    t0 600 norw
run_vortex sum    t0 120 norw
run_vortex sumvar t0 900 norw
run_vortex parse  t0 120 norw
not_run_rows vortex-t0-norw mandel nbody matmul poly_mono poly_bi poly_mega

echo "== outputs ==" >&2
python3 /home/z/my-project/scripts/bench/make_outputs.py
echo "== done ==" >&2

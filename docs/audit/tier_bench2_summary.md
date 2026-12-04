# VORTEX Five-Tier Benchmark — Working-Tier Results Summary (tier_bench2)

Source binary: `crates/vortex-bench/src/bin/vortex_tier_bench/` (main.rs +
graphs.rs + exec_cells.rs).
Raw stdout archive: `/home/z/my-project/logs/tier_bench2.log`; stderr wall
traces: `/home/z/my-project/logs/tier_bench2.err`; convention mirrors:
`docs/audit/tier_bench2.log`.
Run date: 2026-12-04, release profile, containerized Linux, `std::time::Instant`,
median of 5 samples of fixed iteration counts, exit code 0. No number below is
invented; every cell is copied from the archived run.

What changed since the archived `tier_bench.log` run: T2 and T4 are no longer
stats-only compile-cost rows. The tiers now lower verified kernel graphs to UGB
code (`compile_t2_executable` / `compile_t4_executable` — verify + passes +
`vortex_t2::emit`), the lowered code assembles, passes the UGB verifier, and
executes on the T1 executor, and the concrete graph evaluator
(`vortex_t2::eval`) proves the pre-pass and post-pass words against the T0/T1
reference pins. The checksum contract now spans four executing tiers.

## Tier x Kernel Matrix (checksum | ns/op | verification)

| kernel | T0 (interp) | T1 (plan+exec) | T2 (exec pipeline) | T4 (exec pipeline) | agreement |
|---|---|---|---|---|---|
| fib (n=30) | 832040, 2,180,906,737 | 832040, 690,020,982 (iters=3) | 832040, 13,810 (iters=2) | 832040, 13,796 (iters=2) | x4 tiers agree |
| sum (N=1e6) | 500000500000, 472,162,583 | 500000500000, 119,504,030 (iters=20) | 500000500000, 152,946,463 (iters=2) | 500000500000, 149,934,025 (iters=2) | x4 tiers agree |
| sumvar (N=1e7) | 327643746624, 6,953,191,511 | 327643746624, 1,734,044,261 (iters=5) | 327643746624, 2,063,715,764 (iters=1) | 327643746624, 2,071,124,929 (iters=1) | x4 tiers agree |
| parse | NOT-EXECUTABLE (TypeMismatch) | NOT-EXECUTABLE (TypeMismatch) | NOT-EXECUTABLE (no-reference-word) | NOT-EXECUTABLE (no-reference-word) | no contract |

T1 plan_ns: fib 22,251; sum 10,762; sumvar 11,158 (one-time, untimed).
Carried-over honest gap: parse traps `TypeMismatch` on T0/T1 exactly as in the
archived run (the packed word leaves the NV-1 48-bit smallint window); with no
verifiable reference word there is no graph-tier form, so T2/T4 print the typed
reason rather than a checksum.

## T2/T4 working-tier cell detail (from the archived rows)

| kernel | tier | compile_ns (verify+passes+lower) | eval_pre | eval_post | pass rewrites | artifact (instrs/regs/consts) |
|---|---|---|---|---|---|---|
| fib | T2 | 9,008 | 832040 | 832040 | 0/0/0/0 | 16 / 10 / 3 |
| sum | T2 | 7,614 | 500000500000 | 500000500000 | 0/0/0/0 | 13 / 8 / 3 |
| sumvar | T2 | 10,670 | 327643746624 | 327643746624 | 0/0/0/0 | 17 / 12 / 5 |
| fib | T4 | 9,069 | 832040 | 832040 | rounds=1, 0/0/0/0 | 16 / 10 / 3 |
| sum | T4 | 7,903 | 500000500000 | 500000500000 | rounds=1, 0/0/0/0 | 13 / 8 / 3 |
| sumvar | T4 | 11,308 | 327643746624 | 327643746624 | rounds=1, 0/0/0/0 | 17 / 12 / 5 |

The reference kernels are already minimal, so the T2/T4 pass pipelines perform
zero rewrites on them (as on the equivalent hand-written UGB programs); the
rewrite machinery is proven separately by the redundant-sum kernel in the tier
test suites (`cargo test -p vortex-t2 -p vortex-t4`): x+0 and x*1 inside a live
loop are rewritten (T2 peepholed=2 dead=1; T4 algebraic=2) and the evaluated
and executed words stay 500500 on both executors.

Reading the execution numbers: for sum, the lowered T2/T4 output runs the same
loop shape as the T1 plan at ~1.3x its ns/op (152.9 ms vs 119.5 ms per run) — the
lowering emits one register per graph node and Phi updates as MOV pairs, while
the hand-written UGB program accumulates in place. fib's graph form is the
iterative equivalent of the recursive reference program (29 loop iterations vs
2.7M calls), so its 13.8 us vs 690.0 ms says nothing about tier speed; the
contract row is the checksum word, which matches (design 6.2: observational
equivalence ⟦C_k⟧ = ⟦f⟧).

## Demo-graph compile-cost cells (unchanged shape, honest stats-only)

| tier | iters | ns/call | representative stats |
|---|---|---|---|
| T2 (compile_t2) | 200 | 895 | nodes=23 folded=6 specialized=0 peepholed=5 dead=0 budget_used_ns=2300 |
| T4 (compile_t4) | 200 | 4,759 | rounds=2 folded=1 algebraic=0 bitwise=0 dead=2 work=184; trace: 3 guards, deopt limit disables 1 |
| pipeline (Driver, 5 families) | 200 | 21,121 | stages=19 rewrites=12 micros=81 |

The CLI demo shape is straight-line (no counted loop) and sits outside the
documented kernel lowering contract, so these cells remain compile-cost
measurements rather than executing cells.

## Pass sweep (34 entry points)

Same set as the archived run; all rows re-measured this run (e.g. fold_constants
139 rewrites, global_value_number 254, sccp 328; loop transforms report their
typed LoopError or 0 rewrites on the fixture shapes). See the archived log for
the full sweep table.

## Verification gates (all green, this run)

- `cargo test -p vortex-t2 -p vortex-t4 -p vortex-bench`: exit 0, 23 passed /
  0 failed; new executable-contract suites: vortex-t2 exec 5 tests,
  vortex-t4 exec 5 tests.
- `cargo test --workspace`: exit 0, 678 passed / 0 failed (baseline 668 + 10 new).
- `cep_lint`: 0 findings (291 files, 27 rules) — no new findings.
- Full bench run exit code 0; total process wall 187,838,200,255 ns.

## Reproduce

```
source /home/z/my-project/scripts/env.sh
cd /home/z/my-project/VORTEX
cargo build --release -p vortex-bench --bins
target/release/vortex_tier_bench > /home/z/my-project/logs/tier_bench2.log
cargo run -q --offline -p cep_lint -- .
```

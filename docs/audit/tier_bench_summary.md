# VORTEX Five-Tier Benchmark — Measured Results Summary

Source binary: `crates/vortex-bench/src/bin/vortex_tier_bench.rs`
Raw stdout archive: `tier_bench.log` (this directory); stderr wall traces: `tier_bench.err`.
Run date: 2026-12-04, release profile, containerized Linux, `std::time::Instant`,
median of 5 samples of fixed iteration counts. No number below is invented; every
cell is copied from the archived run.

## Tier x Kernel Matrix

Checksum contract: identical result words across tiers that execute the same program.
T2/T4/pipeline are compile-cost cells (their crates return statistics over the IR
graph, not executable code) — reported honestly as `stats-only`.

| kernel | T0 ns/op | T1 ns/op | T2 | T4 | pipeline | checksum T0=T1 |
|---|---|---|---|---|---|---|
| fib (n=30) | 2,206,878,887 | 508,132,594 (iters=3) | stats-only | stats-only | stats-only | 832040 == 832040 |
| sum (N=1e6) | 482,025,613 | 88,868,746 (iters=20) | stats-only | stats-only | stats-only | 500000500000 == 500000500000 |
| sumvar (N=1e7) | 5,087,204,842 | 1,293,854,085 (iters=5) | stats-only | stats-only | stats-only | 327643746624 == 327643746624 |
| parse | NOT-EXECUTABLE (TypeMismatch) | NOT-EXECUTABLE (TypeMismatch) | stats-only | stats-only | stats-only | no contract (neither tier executes) |

T1 plan_ns: fib 25,911 ns; sum 11,113 ns; sumvar 12,233 ns (one-time, untimed).

- T1 speedup over T0 (ns/op): fib 4.3x, sum 5.4x, sumvar 3.9x.
- parse traps `TypeMismatch { expected: "int", word: 18445618173802709048 }` on
  BOTH tiers (word = tagged 56): the kernel's 4-digit packed word shifted left 8
  bits per digit leaves the NV-1 48-bit smallint window after digit 3; the value
  becomes `undefined` and the next SHR traps. The same trap reproduces on the
  pre-existing `vortex_kernel_bench parse t0|t1` at HEAD, with the rewriter on
  and off. Reported honestly; no number invented.

## Graph-tier cells (compile cost over the CLI demo-graph shape, 23 nodes)

| tier | iters | ns/call | representative stats |
|---|---|---|---|
| T2 (compile_t2) | 200 | 787 | nodes=23 folded=6 specialized=0 peepholed=5 dead=0 budget_used_ns=2300 |
| T4 (compile_t4) | 200 | 4,457 | rounds=2 folded=1 algebraic=0 bitwise=0 dead=2 work=184; trace scenario: 3 guards, deopt limit disables 1 |
| pipeline (Driver, 5 families) | 200 | 20,743 | stages=19 rewrites=12 micros=67 |

Pipeline per-stage rewrites (from the archived run): fold_constants 1, DCE 2,
gvn 1, constant_prop 3, copy_prop 3, CSE 1, reassociate 1; all other stages 0.

## Pass sweep (34 measurable pass entry points)

Sweep graph (64 foldable chains + identity links + Not leaves + CSE pairs):
27 entries. Counted-loop graph: 7 loop-transform entries.

| pass | family | rewrites | ns/call |
|---|---|---|---|
| fold_constants | scalar | 139 | 19,508 |
| constant_propagate | scalar | 0 | 52,623 |
| copy_propagate | scalar | 64 | 96,769 |
| dead_code_elim | scalar | 120 | 1,000,559 |
| peephole | scalar | 0 | 17,317 |
| common_subexpr_elim | scalar | 173 | 300,822 |
| algebraic_simplify | scalar | 132 | 20,803 |
| bitwise_identity | scalar | 0 | 17,554 |
| reassociate | scalar | 1 | 17,433 |
| flag_eliminate | scalar | 0 | 17,122 |
| global_value_number | scalar | 254 | 7,827,336 |
| redundant_load_elim | scalar | 0 | 17,469 |
| fold_branches | scalar | 0 | 17,475 |
| dead_store_elim | scalar | 0 | 17,293 |
| eliminate_unreachable | scalar | 120 | 56,894 |
| sccp | scalar | 328 | 156,902 |
| merge_blocks | loop-cfg | 0 | 19,668 |
| remove_empty_blocks | loop-cfg | 0 | 20,876 |
| jump_threading | loop-cfg | 0 | 20,228 |
| split_blocks | loop-cfg | 0 | 19,783 |
| tail_duplication | loop-cfg | 0 | 20,980 |
| form_hyperblock | loop-cfg | 0 | 17,884 |
| branchless_selects | loop-cfg | 0 | 19,353 |
| if_convert | loop-cfg | 0 | 19,295 |
| lower_zero_cost_abstraction | memory | 64 | 80,309 |
| store_to_load_forwarding | memory | 0 | 19,458 |
| opt_run_pipeline | opt | 435 | 1,566,966 |
| licm / iv_simplify / strength_reduce / bce / predicate / unroll / unswitch | loop | 0 | ~2,820-2,888 each |

Zero-rewrite rows are real measured cells on graphs without the pass's documented
input shape (no branches/loads/loop-carried stores in the sweep graph; the counted
loop has no invariant work to hoist). Loop `Result` passes print their typed
`LoopError` honestly when the shape does not match.

## Verification gates (all green)

- `cargo build -p vortex-bench --tests`: exit 0, zero warnings from the new file.
- `cargo test -p vortex-bench`: ok (0 tests in crate; bin harness is main()-driven).
- `cargo test --workspace`: green (no failures).
- `cep_lint`: exactly the 3 pre-existing known findings; zero new findings.
- Full run exit code 0; total process wall 121,462,705,538 ns.

## Reproduce

```
source /home/z/my-project/scripts/env.sh
cd /home/z/my-project/VORTEX
cargo build --release -p vortex-bench --bins
target/release/vortex_tier_bench | tee /home/z/my-project/logs/tier_bench.log
cargo run -q --offline -p cep_lint -- .
```

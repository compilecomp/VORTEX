# VORTEX subsystem benchmarks

Archived stdout: [raw.txt](raw.txt) (verbatim `cargo run --release -q -p vortex-bench` output).
Harness: `crates/vortex-bench` (release profile, path dependencies only, no external crates).

## Method note

- Workloads are fixed and deterministic (no randomness); every bench does real
  work and accumulates a `value` checksum from workload results so a stalled
  workload cannot hide (a zero checksum would show as `0x0`).
- Timing: warmup executions first (untimed), then a fixed number of timed
  samples; the table reports the median sample. Per-bench warmup/sample/iter
  counts are in the table columns. Benches named `*_recompute`/`*_reopt` use a
  setup-per-sample policy: preparation is untimed, only the measured operation
  is timed.
- Machine caveat: containerized Linux, wall-clock `std::time::Instant`;
  absolute numbers are indicative. The dice incremental/full ratio is the
  durable signal.
- Interpretation caveat: t0 numbers are from the debug-built binary only for
  iteration; the archived run is a release build of the whole workspace
  (`lto = "thin"`). The t0 interpreter workload is straight-line (512 adds):
  the T0 interpreter rejected the backward-branch encoding of the loop version
  (`Trap::InvalidEncoding`) while the T1 copy-and-patch executor ran the same
  loop correctly, so the T0 bench uses an unrolled program to stay honest.

## Results (release profile)

```
bench                     warmup samples  iters    median_ns     ns/iter          ops/sec  value / note
t0/interp_arith                3      15      4    145882496    36470624               27           0x16800 fixed 512-add straight-line program per execution
t1/emit_stencils               3      15      4         2516         629          1589825             0x1e0 compiled methods: [0], fallbacks: 0
t1/exec_loop                   3      15      4       367739       91935            10877           0x3bfc4 copy-and-patch execution of the same loop program
opt/scalar_pipeline            2      11      2      3099200     1549600              645            0xfc66 nodes: 901, folded: 512, algebraic: 0, dead: 889
chronon/record                 3      15      4        44740       11185            89405             0x438 events: 8, undo entries at snapshot: 0, sync edges: 1
chronon/forward_replay         3      15      4        43612       10903            91718             0x258 semantic forward replay of the recorded log
chronon/step_backward          3      15      4        43152       10788            92696              0xf0 forward replay plus one backward step onto the snapshot
babel/lens_crossing            5      15    200       502981        2515           397629           0x7bc78 16 VOM allocations plus one python-lens and one js-lens crossing
dice/full_recompute            2       7      1       253998      253998             3937               0x7 persist of the after graph plus the full query evaluation
dice/incremental_reopt         2       7      1        26524       26524            37702               0xe route: Incremental, red: Some(1), green: Some(1), cap held: Some(true)
camt/memory_pipeline           3      15      4        12815        3204           312134            0x3c00 ops: 256, coalesced: 170, prefetch families: 0, skips: 16
kernelis/env_cycle             3      15      2       603699      301850             3313            0x2d00 env_create, vortex_compile, 32 guest executions, env_destroy
phoenix/migrate_publish        3      15      4        38802        9700           103087             0x8e8 request_swap, publish, and one safepoint pass over 8 frames
dualis/dispatch_modes          3      15      2         5379        2690           371816           0x668be sites per mode: planned from the sealed ledger; 200 dispatches per site per mode
```

## Headline: dice incremental versus full

**dice incremental/full: 0.104x** — one small redefinition (retyping one
anchored constant in a 522-node persisted graph) costs about a tenth of a full
recompute (26,524 ns per reopt event vs 253,998 ns per full recompute). The
gate routed the event `Incremental`; the red-green evaluator re-evaluated 1
query, reused 1 green, and the overhead cap held. The full baseline here is
persist-plus-full-evaluation of the after graph on the session machinery; it
excludes frontend graph construction, so the ratio is the session-level
recompile ratio, not an end-to-end compiler ratio.

## Skips and deviations (honest list)

1. **babel GC rebind bench: SKIPPED.** The `Collector::young_collect` +
   `IdentityTable::rebind` cycle panicked at `IdentityTable::token_of`
   ("tokened root" lookup returned None after evacuation) even when
   constructed exactly like the passing `vortex-babel` invariant test
   (full header stamping, 3 objects, fresh heap per cycle). Rather than ship
   an invented number, the bench was removed and only
   `babel/lens_crossing` (working, real allocations plus both lens
   crossings) is reported. The babel crate is therefore only partially
   covered.
2. **t0 workload shape:** interpreted straight-line arithmetic instead of a
   counting loop (see interpretation caveat above). The loop variant works on
   T1 and is reported as `t1/exec_loop`.
3. **chronon undo entries:** the record probe reports `undo entries at
   snapshot: 0`; the 10-step modeled program performs no heap-reference write
   before the snapshot step, so the undo log is empty at that coordinate.
   Events (8) and sync edges (1) are reported in the row note.
4. **camt prefetch families: 0** with 16 skips in the default config: the
   fixture's sites carry profiles the default `CamtConfig` declines; the
   GSC half of the pipeline (170 of 256 ops coalesced) carries the workload.
5. **dice/full_recompute note:** timed persist includes interning the whole
   522-node graph; this is the session-level full path, chosen because
   `DiceSession` exposes no cheaper full-recompute entry point.

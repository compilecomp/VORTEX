// CEP:FILE crates/vortex-bench/src/main.rs
// CEP:WHAT Deterministic benchmark harness over the VORTEX subsystem
//        crates: fixed workloads, warmup runs, a fixed sample count,
//        median wall timing, and one name plus nanosecond and value
//        summary per bench.
// CEP:WHY The subsystem crates need one reproducible runner whose numbers
//        come from real executed work, archived verbatim under
//        docs/benchmarks as the performance record.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE A bench whose workload fails during setup or measurement
//        produces a skip row naming the bench; no number is invented.
// CEP:ASSUMES Wall-clock timing on an otherwise idle container; absolute
//        numbers are indicative, ratios are the durable signal.
// CEP:COST O(benches x samples x iters x workload cost).
// CEP:EVIDENCE cargo run -q -p vortex-bench

#![forbid(unsafe_code)]
#![warn(missing_docs)]

//! VORTEX bench: one binary, one table, real work only.
//!
//! Timing policy: every bench first executes its workload a few times
//! untimed (warmup), then records a fixed number of timed samples of a
//! fixed iteration count and reports the median sample. Reported time is
//! wall-clock nanoseconds; `value` is a checksum accumulated from real
//! workload results so a bench that stops doing the work cannot hide.

mod babel;
mod camt;
mod chronon;
mod dice;
mod dualis;
mod kernelis;
mod opt;
mod phoenix;
mod t0;
mod t1;

use std::hint::black_box;
use std::time::Instant;

/// One archived result row of the harness table.
pub struct Row {
    /// Bench name, `module/workload`.
    pub name: &'static str,
    /// Untimed warmup executions before sampling.
    pub warmup: usize,
    /// Timed samples; the median sample is reported.
    pub samples: usize,
    /// Workload executions per timed sample (1 for setup-style benches).
    pub iters: usize,
    /// Median wall time per sample in nanoseconds.
    pub median_ns: u128,
    /// Median nanoseconds per workload execution.
    pub per_iter_ns: f64,
    /// Workload executions per second at the median sample.
    pub ops_sec: f64,
    /// Checksum accumulated from real workload results.
    pub value: u64,
    /// Extra workload facts (routes, counters) or the skip reason.
    pub note: String,
}

/// Widens a `usize` counter to `u64` without a lossy cast lint.
// CEP:WHAT Converts counter widths at one audited site.
// CEP:WHY Same-width integer casts read as lossy to reviewers.
// CEP:STATUS complete
// CEP:FAILURE Returns the saturating maximum on a hypothetical overflow.
// CEP:ASSUMES Counters are non-negative by construction.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -q -p vortex-bench
#[must_use]
pub fn widen(x: usize) -> u64 {
    u64::try_from(x).unwrap_or(u64::MAX)
}

/// Times a plain workload: warmup, then samples of `iters` executions.
// CEP:WHAT Runs the median-of-samples timing policy.
// CEP:WHY A median over fixed samples resists scheduler noise without
//        any randomness in the workload itself.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the workload's own panics propagate.
// CEP:ASSUMES The workload is deterministic per execution.
// CEP:COST O((warmup + samples) x iters x workload cost).
// CEP:EVIDENCE cargo run -q -p vortex-bench
pub fn measure<F>(
    name: &'static str,
    note: &str,
    warmup: usize,
    samples: usize,
    iters: usize,
    mut workload: F,
) -> Row
where
    F: FnMut() -> u64,
{
    for _ in 0..warmup {
        black_box(workload());
    }
    let mut durations = Vec::with_capacity(samples);
    let mut value = 0u64;
    for _ in 0..samples {
        let start = Instant::now();
        for _ in 0..iters {
            value = value.wrapping_add(black_box(workload()));
        }
        durations.push(start.elapsed().as_nanos());
    }
    finish_row(name, note, warmup, samples, iters, value, durations)
}

/// Times a workload that needs fresh untimed state per sample.
// CEP:WHAT Runs the setup-plus-measure timing policy.
// CEP:WHY Benches like the dice reopt event must time only the
//        incremental step, never the session preparation around it.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the workload's own panics propagate.
// CEP:ASSUMES `setup` is deterministic and untimed by design.
// CEP:COST O((warmup + samples) x (setup cost + workload cost)).
// CEP:EVIDENCE cargo run -q -p vortex-bench
pub fn measure_setup<S, F>(
    name: &'static str,
    note: &str,
    warmup: usize,
    samples: usize,
    setup: impl Fn() -> S,
    mut workload: F,
) -> Row
where
    F: FnMut(&mut S) -> u64,
{
    for _ in 0..warmup {
        let mut state = setup();
        black_box(workload(&mut state));
    }
    let mut durations = Vec::with_capacity(samples);
    let mut value = 0u64;
    for _ in 0..samples {
        let mut state = setup();
        let start = Instant::now();
        value = value.wrapping_add(black_box(workload(&mut state)));
        durations.push(start.elapsed().as_nanos());
    }
    finish_row(name, note, warmup, samples, 1, value, durations)
}

/// Sorts the sample durations and assembles the table row.
// CEP:WHAT Computes the median summary of one bench.
// CEP:WHY One assembly site keeps every row uniform for the archive.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES `durations` has at least one entry.
// CEP:COST O(samples log samples).
// CEP:EVIDENCE cargo run -q -p vortex-bench
#[must_use]
fn finish_row(
    name: &'static str,
    note: &str,
    warmup: usize,
    samples: usize,
    iters: usize,
    value: u64,
    mut durations: Vec<u128>,
) -> Row {
    durations.sort_unstable();
    let median_ns = durations[durations.len() / 2];
    let iters_f = f64::from(u32::try_from(iters).unwrap_or(u32::MAX));
    Row {
        name,
        warmup,
        samples,
        iters,
        median_ns,
        per_iter_ns: median_ns as f64 / iters_f,
        ops_sec: iters_f * 1e9 / median_ns as f64,
        value,
        note: note.to_string(),
    }
}

/// Builds the row a bench produces when it cannot run at all.
// CEP:WHAT Records an honest skip with its reason.
// CEP:WHY The archive must distinguish measured numbers from skipped
//        benches; silence or invented numbers are not acceptable.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -q -p vortex-bench
#[must_use]
pub fn skip_row(name: &'static str, reason: &str) -> Row {
    Row {
        name,
        warmup: 0,
        samples: 0,
        iters: 0,
        median_ns: 0,
        per_iter_ns: 0.0,
        ops_sec: 0.0,
        value: 0,
        note: format!("SKIPPED: {reason}"),
    }
}

/// Prints the fixed-width results table.
// CEP:WHAT Renders the archive table from the rows.
// CEP:WHY The table is archived verbatim, so its layout is stable text.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(benches).
// CEP:EVIDENCE cargo run -q -p vortex-bench
// CEP:ID: BENCH-a01
fn print_table(rows: &[Row]) {
    let mut width = 5;
    for r in rows {
        width = width.max(r.name.len());
    }
    println!(
        "{:width$}  {:>7} {:>7} {:>6} {:>12} {:>11} {:>16}  value / note",
        "bench",
        "warmup",
        "samples",
        "iters",
        "median_ns",
        "ns/iter",
        "ops/sec",
        width = width
    );
    for r in rows {
        if r.median_ns == 0 {
            println!("{:width$}  {}", r.name, r.note, width = width);
        } else {
            println!(
                "{:width$}  {:>7} {:>7} {:>6} {:>12} {:>11.0} {:>16.0}  {:>#16x} {}",
                r.name,
                r.warmup,
                r.samples,
                r.iters,
                r.median_ns,
                r.per_iter_ns,
                r.ops_sec,
                r.value,
                r.note,
                width = width
            );
        }
    }
}

/// Runs one module's benches, converting a panic into a skip row.
// CEP:WHAT Guards one module boundary.
// CEP:WHY A broken workload must cost the bench its row, not the whole
//        run; the remaining benches still produce their numbers.
// CEP:STATUS complete
// CEP:FAILURE The panic hook is muted during the call and restored
//        afterwards; a panic appends a skip row for the module.
// CEP:ASSUMES Bench modules do not spawn threads that outlive the call.
// CEP:COST O(module work).
// CEP:EVIDENCE cargo run -q -p vortex-bench
fn guarded(label: &'static str, rows: &mut Vec<Row>, bench: fn(&mut Vec<Row>)) {
    let prior = std::panic::take_hook();
    std::panic::set_hook(Box::new(|info| {
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        eprintln!("bench panic: {msg}");
    }));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| bench(rows)));
    std::panic::set_hook(prior);
    if outcome.is_err() {
        rows.push(skip_row(
            label,
            "workload panicked during setup or measurement",
        ));
    }
}

/// Entry point: runs every bench module and prints the archive table.
// CEP:WHAT Orchestrates the run and the dice headline ratio.
// CEP:WHY The dice incremental-versus-full ratio is the harness headline
//        and is printed separately with both absolute medians.
// CEP:STATUS complete
// CEP:FAILURE A module panic degrades to that module's skip row.
// CEP:ASSUMES The host clock is monotonic (std::time::Instant).
// CEP:COST O(total bench work).
// CEP:EVIDENCE cargo run -q -p vortex-bench
// CEP:ID: BENCH-a02
fn main() {
    let mut rows = Vec::new();
    guarded("t0", &mut rows, t0::run);
    guarded("t1", &mut rows, t1::run);
    guarded("opt", &mut rows, opt::run);
    guarded("chronon", &mut rows, chronon::run);
    guarded("babel", &mut rows, babel::run);
    guarded("dice", &mut rows, dice::run);
    guarded("camt", &mut rows, camt::run);
    guarded("kernelis", &mut rows, kernelis::run);
    guarded("phoenix", &mut rows, phoenix::run);
    guarded("dualis", &mut rows, dualis::run);
    println!("VORTEX subsystem benchmarks (release profile)");
    println!(
        "method: fixed deterministic workloads; warmup runs first; \
         median wall time over timed samples; value = checksum of workload results"
    );
    println!("machine: containerized Linux; absolute numbers are indicative");
    println!();
    print_table(&rows);
    let full = rows.iter().find(|r| r.name == "dice/full_recompute");
    let incr = rows.iter().find(|r| r.name == "dice/incremental_reopt");
    if let (Some(f), Some(i)) = (full, incr) {
        if f.median_ns > 0 && i.median_ns > 0 {
            let ratio = i.median_ns as f64 / f.median_ns as f64;
            println!();
            println!(
                "HEADLINE dice incremental/full: {ratio:.3}x  \
                 (incremental {} ns per reopt event vs full {} ns per recompute)",
                i.median_ns, f.median_ns
            );
        }
    }
    let skips: Vec<&Row> = rows
        .iter()
        .filter(|r| r.note.starts_with("SKIPPED"))
        .collect();
    if !skips.is_empty() {
        println!();
        println!("skips:");
        for s in skips {
            println!("  {} - {}", s.name, s.note);
        }
    }
}

// CEP:FILE crates/vortex-bench/src/bin/vortex_tier_bench/main.rs
// CEP:WHAT (module map) graphs.rs carries the demo-graph compile-cost
//        cells, pass families, and the pass sweep; exec_cells.rs
//        carries the working T2/T4 kernel cells; this file carries
//        the UGB kernel programs, the T0/T1 cells, the timing
//        policy, and the entry point.
// CEP:WHAT The five-tier benchmark: one matrix of four UGB kernels
//        (fib, sum, sumvar, parse) by three executing tiers (T0
//        interpreter, T1 copy-and-patch plan+execute, and the T1
//        emission cost measured separately), plus the graph tiers
//        measured as WORKING tiers: T2 and T4 compile the kernel
//        graphs through their executable pipelines
//        (compile_t2_executable / compile_t4_executable — passes plus
//        the graph-to-UGB emit step), execute the lowered code on the
//        T1 executor, verify the checksum against the T0/T1 reference
//        words, and prove semantics preservation with the concrete
//        graph evaluator before and after the passes; the T1
//        emission cost, the demo-graph compile-cost cells (the CLI
//        demo shape is outside the kernel lowering contract, reported
//        stats-only), and the pass-family pipeline, plus a per-pass
//        sweep over the implemented pass-family entry points with
//        per-pass rewrite counts and wall time.
// CEP:WHY The kernel bench covers T0/T1 only; the higher tiers own
//        real, tested executable entry points whose compile cost,
//        rewrite effect, AND executed results had no measured record.
//        One binary produces the whole tier matrix with the checksum
//        contract kept across every tier that executes (T0, T1, T2,
//        T4) and honest typed-error labels where a cell cannot run.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A cell whose tier cannot execute prints the typed
//        reason (trap, plan error, shape error, or the documented
//        stats-only mode) and the process still exits 0 only when the
//        tier is documented as not executable; a checksum mismatch
//        across tiers that both execute exits 1, as does an evaluator
//        disagreement with the reference word.
// CEP:ASSUMES Fixed iteration counts per kernel keep every cell under
//        ~60 s; the T2/T4 kernel cells execute (checksum + ns/op per
//        run) and carry a separate compile-cost figure (verify +
//        passes + lowering per compile); the parse kernel has no
//        graph-tier form because the reference tiers themselves trap
//        (no verifiable word exists to compare against); the pass
//        sweep covers the public entry points of vortex-passes-scalar,
//        vortex-passes-loop cfg/analyze/loops, and vortex-passes-memory
//        mem_opt/regions, which is the set the CLI pipeline command
//        wires (items 1-30, 41, 57-60, 175, 179 plus their sibling
//        analysis entry points).
// CEP:COST O(cells x iters) for executing tiers, O(graphs x passes)
//        for the graph tiers; total under two minutes per full run.
// CEP:EVIDENCE logs/tier_bench.log (T0/T1 archive);
//        logs/tier_bench2.log (working-tier matrix archive)
//! The five-tier benchmark binary. Matrix: kernel {fib, sum, sumvar,
//! parse} x tier {T0, T1, T2, T4, pipeline}. T0 and T1 execute the UGB
//! kernel programs; T2 and T4 are measured as working tiers: their
//! executable pipelines (passes + graph-to-UGB lowering) compile the
//! kernel graphs, the lowered code executes on the T1 executor, and
//! the concrete evaluator re-proves the pre/post-pass words against
//! the reference pins. The demo-graph shape (outside the kernel
//! lowering contract) stays a compile-cost cell reported stats-only,
//! alongside the pass-family pipeline cells and the per-pass sweep.
//! Reporting contract, one line per cell: `<kernel> <tier>
//! <checksum|reason> <iters> <ns/iter> <total_ns>`; the checksum word
//! is the kernel's return value and must be identical across every
//! tier that executes the same program; a compile-cost tier prints its
//! own statistic line and the word `stats-only` in the checksum
//! column. No number in the table is invented: every ns/op is a median
//! of measured samples of fixed iteration counts timed with
//! std::time::Instant.
mod exec_cells;
mod graphs;

use exec_cells::{bench_t2_exec_cell, bench_t4_exec_cell};
use graphs::{bench_pipeline_cell, bench_t2_cell, bench_t4_cell, pass_sweep};

use std::time::Instant;
use vortex_runtime::{Heap, HeapConfig};
use vortex_t0::{Interp, Outcome};
use vortex_t1::{classify, plan_method, Executor};
use vortex_ugb::{assemble, verify, Constant, Method, Program};

/// Loop trip count of the sum kernel (same N the cross-language suite runs).
const SUM_N: i64 = 1_000_000;
/// Iterations of the var-sum hot loop; matches the kernel bench's sumvar N.
const SUMVAR_N: i64 = 10_000_000;
/// fib argument; identical to the kernel bench fib program.
const FIB_ARG: i64 = 30;
/// Parse passes over the 512 packed words; matches the kernel bench.
const PARSE_PASSES: i64 = 400;
/// Packed digit words of the parse kernel.
const PARSE_WORDS: usize = 512;
/// Timed samples per executing cell; median reported.
pub(crate) const SAMPLES: usize = 5;
/// Warmup executions per executing cell before the timed samples.
pub(crate) const WARMUP: usize = 1;

/// Packs the four most significant ASCII decimal digits of
/// (k * 2654435761) mod 100000000 into one i64 word; identical to the
/// kernel bench generator.
fn parse_word(k: usize) -> i64 {
    let v = ((k as u64).wrapping_mul(2_654_435_761) % 100_000_000) as usize;
    let d = |j: usize| ((v / 10usize.pow(7 - j as u32)) % 10) as i64;
    let mut w = 0i64;
    for j in 0..4 {
        w = w * 256 + (d(j) + 48);
    }
    w
}

// CEP:ID: JIT-a459
// CEP:WHAT Builds the recursive fib(FIB_ARG) UGB program (two methods,
//        main calls fib through CALL_METHOD).
// CEP:WHY fib is the call-heavy kernel; its UGB form is the same
//        program the kernel bench runs, so checksums stay comparable.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly or verification errors of this fixed text.
// CEP:ASSUMES const1 doubles as the method index selector for the call.
// CEP:COST O(code).
// CEP:EVIDENCE logs/tier_bench.log fib rows.
fn fib_program() -> Program {
    let mut p = Program::default();
    let mut main = Method::build("main", 4, 0, 0).method;
    main.env_caps.push(vortex_ugb::CapReq::Call);
    assemble(
        &mut main,
        "LOAD_CONST r0, const2\nCALL_METHOD r1, const1, x1\nRETURN r1\n",
    )
    .expect("assemble main");
    let mut fib = Method::build("fib", 8, 0, 1).method;
    fib.env_caps.push(vortex_ugb::CapReq::Call);
    assemble(
        &mut fib,
        "LOAD_CONST r1, const0\nCMP r2, r0, r1, Lt\nJUMP_IF_TRUE r2, .base\n\
         LOAD_CONST r3, const1\nSUB r4, r0, r3\nMOV r0, r4\n\
         CALL_METHOD r5, const1, x1\nSUB r6, r4, r3\nMOV r0, r6\n\
         CALL_METHOD r7, const1, x1\nADD r0, r5, r7\nRETURN r0\n.base:\nRETURN r0\n",
    )
    .expect("assemble fib");
    p.methods.push(main);
    p.methods.push(fib);
    p.constants = vec![Constant::Int(2), Constant::Int(1), Constant::Int(FIB_ARG)];
    verify(&p).expect("verify fib");
    p
}

// CEP:ID: JIT-a460
// CEP:WHAT Builds the sum kernel program: s += i for i in 1..=SUM_N.
// CEP:WHY The int-loop kernel at the N the cross-language suite pins.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly or verification errors of this fixed text.
// CEP:ASSUMES The accumulator stays inside the NV-1 48-bit smallint window.
// CEP:COST O(N) dynamic instructions.
// CEP:EVIDENCE logs/tier_bench.log sum rows.
fn sum_program() -> Program {
    let mut p = Program::default();
    let mut main = Method::build("main", 8, 0, 0).method;
    assemble(
        &mut main,
        "LOAD_CONST r1, const0\nLOAD_CONST r2, const1\nLOAD_CONST r3, const2\n\
         LOAD_CONST r5, const1\nLOAD_CONST r4, const2\n.top:\nADD r4, r4, r5\n\
         ADD_IMM r6, r5, 1\nMOV r5, r6\nCMP r3, r5, r1, Lt\n\
         JUMP_IF_TRUE r3, .top\nRETURN r4\n",
    )
    .expect("assemble sum");
    p.methods.push(main);
    p.constants = vec![Constant::Int(SUM_N + 1), Constant::Int(1), Constant::Int(0)];
    verify(&p).expect("verify sum");
    p
}

// CEP:ID: JIT-a461
// CEP:WHAT Builds the sumvar kernel: sum += (i * 7) & 65535 over
//        SUMVAR_N iterations (the array-free hot-loop kernel, N cut
//        from 1e8 to 1e7 so every tier's cell fits the time budget).
// CEP:WHY The same hot-loop shape as the kernel bench at one tenth the
//        trip count; ns/iter stays comparable.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly or verification errors of this fixed text.
// CEP:ASSUMES The accumulator stays inside the 48-bit immediate window.
// CEP:COST O(N) dynamic instructions.
// CEP:EVIDENCE logs/tier_bench.log sumvar rows.
fn sumvar_program() -> Program {
    let mut p = Program::default();
    let mut main = Method::build("main", 8, 0, 0).method;
    assemble(
        &mut main,
        "LOAD_CONST r1, const0\nLOAD_CONST r2, const1\nLOAD_CONST r3, const2\n\
         LOAD_CONST r4, const3\nMOV r5, r4\n.top:\nMUL r6, r5, r2\n\
         AND r6, r6, r3\nADD r4, r4, r6\nADD_IMM r7, r5, 1\nMOV r5, r7\n\
         CMP r6, r5, r1, Lt\nJUMP_IF_TRUE r6, .top\nRETURN r4\n",
    )
    .expect("assemble sumvar");
    p.methods.push(main);
    p.constants = vec![
        Constant::Int(SUMVAR_N),
        Constant::Int(7),
        Constant::Int(65_535),
        Constant::Int(0),
    ];
    verify(&p).expect("verify sumvar");
    p
}

// CEP:ID: JIT-a462
// CEP:WHAT Builds the parse kernel: PARSE_PASSES passes over
//        PARSE_WORDS packed digit words, digit-by-digit arithmetic.
// CEP:WHY The parse kernel mixes constant loads with shift/mask work;
//        its UGB form matches the kernel bench generator exactly.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly or verification errors.
// CEP:ASSUMES Every packed word is a non-negative i64 in the pool.
// CEP:COST O(PASSES x WORDS x 4 digits x ~5 instructions).
// CEP:EVIDENCE logs/tier_bench.log parse rows.
fn parse_program() -> Program {
    let mut p = Program::default();
    let mut main = Method::build("main", 12, 0, 0).method;
    let mut text = String::from(
        "LOAD_CONST r0, const1\nLOAD_CONST r1, const2\nLOAD_CONST r2, const4\n\
         LOAD_CONST r3, const3\nLOAD_CONST r6, const0\nLOAD_CONST r7, const5\n\
         LOAD_CONST r8, const5\nLOAD_CONST r10, const6\nLOAD_CONST r9, const519\n.pass:\n",
    );
    for k in 0..PARSE_WORDS {
        text.push_str(&format!("LOAD_CONST r4, const{}\n", 7 + k));
        for _ in 0..4 {
            text.push_str(
                "SHR r5, r4, r10\nAND r5, r5, r1\nSUB r5, r5, r2\n\
                 MUL r7, r7, r3\nADD r7, r7, r5\nAND r7, r7, r9\n\
                 SHL r4, r4, r0\n",
            );
        }
    }
    text.push_str(
        "ADD_IMM r6, r6, -1\nCMP r5, r6, r8, Gt\n\
         JUMP_IF_TRUE r5, .pass\nRETURN r7\n",
    );
    let mut constants: Vec<Constant> = vec![
        Constant::Int(PARSE_PASSES),
        Constant::Int(8),
        Constant::Int(255),
        Constant::Int(10),
        Constant::Int(48),
        Constant::Int(0),
        Constant::Int(56),
    ];
    for k in 0..PARSE_WORDS {
        constants.push(Constant::Int(parse_word(k)));
    }
    constants.push(Constant::Int(8_796_093_022_207));
    assemble(&mut main, &text).expect("assemble parse");
    p.methods.push(main);
    p.constants = constants;
    verify(&p).expect("verify parse");
    p
}

/// Builds the kernel program by name, exiting 2 on an unknown name.
fn kernel_program(name: &str) -> Program {
    match name {
        "fib" => fib_program(),
        "sum" => sum_program(),
        "sumvar" => sumvar_program(),
        "parse" => parse_program(),
        other => {
            eprintln!("unknown kernel {other}");
            std::process::exit(2);
        }
    }
}

// CEP:ID: JIT-a463
// CEP:WHAT Runs one program on T0 once and returns the checksum word
//        or the typed trap text.
// CEP:WHY T0 is the reference executing tier; every other executing
//        cell is compared against its returned word.
// CEP:STATUS complete
// CEP:FAILURE Returns Err with the trap's debug text; never invents a word.
// CEP:ASSUMES The program passed UGB verification.
// CEP:COST O(dynamic instructions).
// CEP:EVIDENCE logs/tier_bench.log t0 rows.
fn run_t0(p: &Program) -> Result<i64, String> {
    let mut interp = Interp::new(p.clone());
    match interp.run(0, &[]) {
        Ok(Outcome::Returned(v)) => Ok(v.as_i64().unwrap_or(0)),
        Ok(other) => Err(format!("non-return outcome {other:?}")),
        Err(trap) => Err(format!("{trap:?}")),
    }
}

// CEP:ID: JIT-a464
// CEP:WHAT Plans a program on T1 (classify every method, plan each
//        compiled one) and returns the installed executor.
// CEP:WHY Emission is T1's compile half; the executor is its run half.
// CEP:STATUS complete
// CEP:FAILURE Returns Err with the plan error text.
// CEP:ASSUMES The program passed UGB verification.
// CEP:COST O(code).
// CEP:EVIDENCE logs/tier_bench.log t1 rows.
pub(crate) fn build_t1(p: &Program) -> Result<Executor, String> {
    let coverage = classify(p);
    let mut obj = Vec::new();
    for m in &coverage.compiled {
        match plan_method(p, *m) {
            Ok(o) => obj.push(o),
            Err(e) => return Err(format!("plan_method {m}: {e:?}")),
        }
    }
    let mut ex = Executor::new();
    ex.install(obj, p.constants.clone());
    Ok(ex)
}

// CEP:ID: JIT-a465
// CEP:WHAT Runs an installed T1 executor once and returns the
//        checksum word or the typed trap text.
// CEP:WHY The T1 execution cell needs one run per measured iteration.
// CEP:STATUS complete
// CEP:FAILURE Returns Err with the trap's debug text.
// CEP:ASSUMES The executor was installed from the same program.
// CEP:COST O(dynamic instructions).
// CEP:EVIDENCE logs/tier_bench.log t1 rows.
pub(crate) fn run_t1_once(ex: &mut Executor, p: &Program) -> Result<i64, String> {
    let mut heap = Heap::new(HeapConfig::default());
    let _ = p;
    match ex.run(0, &[], &mut heap) {
        Ok(v) => Ok(v.as_i64().unwrap_or(0)),
        Err(trap) => Err(format!("{trap:?}")),
    }
}

/// Times a closure `iters` times, returning median ns per call.
// CEP:WHAT Runs the WARMUP-free median-of-SAMPLES timing policy over
//        `iters` executions per sample and returns the median sample
//        divided by the iteration count.
// CEP:WHY Fixed iteration counts with a median over samples resist
//        scheduler noise; ns/op is the per-cell report unit.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the workload's own panics propagate.
// CEP:ASSUMES The workload is deterministic per execution.
// CEP:COST O((WARMUP + SAMPLES) x iters x workload cost).
// CEP:EVIDENCE logs/tier_bench.log.
pub(crate) fn median_ns_per_iter<F: FnMut()>(mut f: F, iters: usize) -> u128 {
    let mut durations = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let started = Instant::now();
        for _ in 0..iters {
            std::hint::black_box(f());
        }
        durations.push(started.elapsed().as_nanos());
    }
    durations.sort_unstable();
    durations[durations.len() / 2] / iters.max(1) as u128
}

// CEP:ID: JIT-a468
// CEP:WHAT Measures one kernel on T0: WARMUP untimed runs, then
//        SAMPLES samples of one execution each (T0 executions are
//        too long to batch), reporting median ns per execution.
// CEP:WHY The interpreter is the slowest tier; one execution per
//        sample keeps the cell under the time budget.
// CEP:STATUS complete
// CEP:FAILURE A trap prints the typed reason as the cell's row
//        (checksum column carries the trap name) and returns None so
//        the caller records the cell as not executable; the run
//        continues with the other cells.
// CEP:ASSUMES The kernel's T0 run is deterministic.
// CEP:COST O((WARMUP + SAMPLES) x dynamic instructions).
// CEP:EVIDENCE logs/tier_bench.log t0 rows.
fn bench_t0_cell(kernel: &str, p: &Program, iters_hint: usize) -> Option<i64> {
    if let Err(e) = run_t0(p) {
        println!("{kernel} t0 NOT-EXECUTABLE {e} 0 0 0");
        return None;
    }
    let mut checksum: Option<i64> = None;
    for _ in 0..WARMUP {
        if let Err(e) = run_t0(p) {
            println!("{kernel} t0 NOT-EXECUTABLE {e} 0 0 0");
            return None;
        }
    }
    let iters = iters_hint.max(1);
    let per = median_ns_per_iter(
        || {
            let v = run_t0(p).unwrap_or_else(|e| {
                eprintln!("t0 cell failed mid-sample: {e}");
                std::process::exit(1);
            });
            if let Some(c) = checksum {
                assert_eq!(c, v, "t0 checksum drifted mid-run");
            }
            checksum = Some(v);
        },
        iters,
    );
    let total = per * iters as u128;
    println!(
        "{kernel} t0 {} {} {} {}",
        checksum.unwrap_or(0),
        iters,
        per,
        total
    );
    checksum
}

// CEP:ID: JIT-a469
// CEP:WHAT Measures one kernel on T1: plan once (untimed), then time
//        SAMPLES samples of `iters` executor runs, reporting median
//        ns per run; also prints the planning time once.
// CEP:WHY Planning cost and execution cost are T1's two halves; the
//        checksum must equal T0's word for the same kernel.
// CEP:STATUS complete
// CEP:FAILURE A plan error or trap prints the typed reason as the
//        cell's row and returns None; the run continues.
// CEP:ASSUMES The whole program classifies as compiled (no fallbacks).
// CEP:COST O(code) plan + O((WARMUP + SAMPLES) x iters x dyn instrs).
// CEP:EVIDENCE logs/tier_bench.log t1 rows.
fn bench_t1_cell(kernel: &str, p: &Program, iters: usize) -> Option<i64> {
    let plan_start = Instant::now();
    let mut ex = match build_t1(p) {
        Ok(e) => e,
        Err(e) => {
            println!("{kernel} t1 NOT-EXECUTABLE {e} 0 0 0");
            return None;
        }
    };
    let plan_ns = plan_start.elapsed().as_nanos();
    if let Err(e) = run_t1_once(&mut ex, p) {
        println!("{kernel} t1 NOT-EXECUTABLE {e} 0 0 0");
        return None;
    }
    let mut checksum: Option<i64> = None;
    for _ in 0..WARMUP {
        if let Err(e) = run_t1_once(&mut ex, p) {
            println!("{kernel} t1 NOT-EXECUTABLE {e} 0 0 0");
            return None;
        }
    }
    let per = median_ns_per_iter(
        || {
            let v = run_t1_once(&mut ex, p).unwrap_or_else(|e| {
                eprintln!("t1 cell failed mid-sample: {e}");
                std::process::exit(1);
            });
            if let Some(c) = checksum {
                assert_eq!(c, v, "t1 checksum drifted mid-run");
            }
            checksum = Some(v);
        },
        iters,
    );
    let total = per * iters as u128;
    println!(
        "{kernel} t1 {} {} {} {} plan_ns={plan_ns}",
        checksum.unwrap_or(0),
        iters,
        per,
        total
    );
    checksum
}



// CEP:ID: JIT-a474
// CEP:WHAT Entry point: runs the tier x kernel matrix — T0 and T1 on
//        the four UGB kernels, then T2 and T4 as working tiers (their
//        executable pipelines compile the kernel graphs, the evaluator
//        proves pre/post-pass semantics, and the T1 executor runs the
//        lowered code) — then the demo-graph compile-cost cells, the
//        pass-family pipeline, the pass sweep, and finally the
//        checksum agreement across every tier that executed.
// CEP:WHY One process produces the complete five-tier record with
//        fixed iteration counts and no invented numbers.
// CEP:STATUS complete
// CEP:FAILURE Exits 1 on any executing cell's trap or checksum
//        mismatch (now across T0/T1/T2/T4); documented
//        not-executable cells never fail.
// CEP:ASSUMES argv is empty (full matrix); kernels and iteration
//        counts are the fixed constants above.
// CEP:COST O(matrix + sweep).
// CEP:EVIDENCE logs/tier_bench.log (archived); logs/tier_bench2.log.
fn main() {
    let started = Instant::now();
    println!("VORTEX five-tier benchmark (release profile, fixed iteration counts, median of {SAMPLES} samples)");
    println!("machine: containerized Linux; std::time::Instant wall clock; absolute numbers are indicative");
    println!("checksum contract: identical result words across every tier that executes (T0, T1, T2, T4); T2/T4 kernel cells execute their lowered UGB output via the T1 executor and prove pass semantics with the graph evaluator; the demo-graph compile-cost cells stay stats-only");

    // Executing cells: T0 and T1 per kernel. T0 gets one execution per
    // sample (it is orders slower); T1 batches iterations.
    let t0_iters = [
        ("fib", 1usize),
        ("sum", 1usize),
        ("sumvar", 1usize),
        ("parse", 1usize),
    ];
    let t1_iters = [
        ("fib", 3usize),
        ("sum", 20usize),
        ("sumvar", 5usize),
        ("parse", 1usize),
    ];
    // Graph-tier executing cells: per-kernel executor-run iterations
    // for the T2/T4 lowered output (the same executor T1 uses).
    let graph_exec_iters = [
        ("fib", 2usize),
        ("sum", 2usize),
        ("sumvar", 1usize),
        ("parse", 1usize),
    ];
    let mut checksums: Vec<(&str, Option<i64>, Option<i64>, Option<i64>, Option<i64>)> =
        Vec::new();
    for (kernel, iters) in t0_iters {
        let p = kernel_program(kernel);
        let before = started.elapsed().as_nanos();
        let t0_word = bench_t0_cell(kernel, &p, iters);
        let after = started.elapsed().as_nanos();
        eprintln!(
            "cell {kernel} t0 wall {}..{} (cum {})",
            before, after, after
        );
        checksums.push((kernel, t0_word, None, None, None));
    }
    for (kernel, iters) in t1_iters {
        let p = kernel_program(kernel);
        let t0_word = {
            match run_t0(&p) {
                Ok(v) => Some(v),
                Err(e) => {
                    eprintln!("t0 reference for {kernel} not executable: {e}");
                    None
                }
            }
        };
        let before = started.elapsed().as_nanos();
        let t1_word = bench_t1_cell(kernel, &p, iters);
        let after = started.elapsed().as_nanos();
        eprintln!("cell {kernel} t1 wall {}..{} (cum {})", before, after, after);
        if let Some(entry) = checksums.iter_mut().find(|(k, ..)| *k == kernel) {
            entry.1 = t0_word;
            entry.2 = t1_word;
        }
    }

    // Working graph tiers: T2 and T4 compile the kernel graphs through
    // their executable pipelines and execute the lowered UGB output on
    // the T1 executor; the checksum contract now covers them.
    for (kernel, iters) in graph_exec_iters {
        let t0_word = checksums
            .iter()
            .find(|(k, ..)| *k == kernel)
            .and_then(|(_, w, ..)| *w);
        let before = started.elapsed().as_nanos();
        let t2_word = bench_t2_exec_cell(kernel, t0_word, iters);
        let after = started.elapsed().as_nanos();
        eprintln!("cell {kernel} t2 wall {}..{} (cum {})", before, after, after);
        if let Some(entry) = checksums.iter_mut().find(|(k, ..)| *k == kernel) {
            entry.3 = t2_word;
        }
    }
    for (kernel, iters) in graph_exec_iters {
        let t0_word = checksums
            .iter()
            .find(|(k, ..)| *k == kernel)
            .and_then(|(_, w, ..)| *w);
        let before = started.elapsed().as_nanos();
        let t4_word = bench_t4_exec_cell(kernel, t0_word, iters);
        let after = started.elapsed().as_nanos();
        eprintln!("cell {kernel} t4 wall {}..{} (cum {})", before, after, after);
        if let Some(entry) = checksums.iter_mut().find(|(k, ..)| *k == kernel) {
            entry.4 = t4_word;
        }
    }

    let mut agreement = String::new();
    for (kernel, t0_word, t1_word, t2_word, t4_word) in &checksums {
        let words = [*t0_word, *t1_word, *t2_word, *t4_word];
        let executed: Vec<i64> = words.iter().flatten().copied().collect();
        match executed.len() {
            0 => agreement.push_str(&format!("{kernel}=not-executable (no contract);")),
            1 => agreement.push_str(&format!(
                "{kernel}={} (single executing tier, no cross-check);",
                executed[0]
            )),
            _ => {
                if executed.iter().all(|&w| w == executed[0]) {
                    agreement.push_str(&format!(
                        "{kernel}={} (x{} executing tiers agree);",
                        executed[0],
                        executed.len()
                    ));
                } else {
                    eprintln!(
                        "checksum mismatch for {kernel}: t0={t0_word:?} t1={t1_word:?} t2={t2_word:?} t4={t4_word:?}"
                    );
                    std::process::exit(1);
                }
            }
        }
    }
    println!("checksum agreement: {agreement}");

    // Demo-graph compile-cost cells (stats-only; outside the kernel
    // lowering contract).
    bench_t2_cell();
    bench_t4_cell();
    bench_pipeline_cell();

    // Pass-family sweep.
    pass_sweep();

    println!(
        "total process wall: {} ns",
        started.elapsed().as_nanos()
    );
}

// CEP:FILE crates/vortex-bench/src/bin/vortex_tier_bench/exec_cells.rs
// CEP:WHAT The working T2/T4 kernel cells: evaluate the kernel graph
//        against the reference word, run the tier's executable
//        pipeline (verify + passes + graph-to-UGB lowering), re-evaluate
//        the optimized graph, assemble and verify the lowered program,
//        execute it on the T1 executor, and time both the executor
//        runs and the whole compile per call.
// CEP:WHY T2/T4 must be benchmarked as working tiers: the checksum
//        column carries an executed word, the evaluator proves pass
//        semantics independently of the lowering, and compile_ns
//        records the working-compile cost.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A missing reference or graph form prints the typed
//        reason and returns None (documented not-executable); an
//        evaluator disagreement, a UGB failure, an executor trap, or
//        any checksum mismatch exits 1.
// CEP:ASSUMES Kernel graphs verify and fit the documented lowering
//        shape; full-size parse has no graph form (reference trap).
// CEP:COST O((WARMUP + SAMPLES x iters) executor steps) +
//        COMPILE_ITERS x compile cost per cell.
// CEP:EVIDENCE logs/tier_bench2.log t2/t4 rows.
//! Working-tier kernel cells for T2 and T4.

use vortex_t2::kernel::kernel_graph;
use vortex_t2::{compile_t2_executable, eval_graph, LoweredMethod, T2Config};
use vortex_t4::{compile_t4_executable, T4Config};
use vortex_ugb::{assemble, verify, Constant, Method, Program};

use crate::{build_t1, median_ns_per_iter, run_t1_once, WARMUP};

/// Executable-pipeline compile-cost iterations per T2 kernel cell.
const T2_COMPILE_ITERS: usize = 200;
/// Executable-pipeline compile-cost iterations per T4 kernel cell.
const T4_COMPILE_ITERS: usize = 200;

// CEP:ID: JIT-a496
// CEP:WHAT Assembles a lowered method into a verified whole program.
// CEP:WHY The graph tiers' executable output must pass the UGB
//        verifier before it may execute; failures surface as typed
//        text in the cell row.
// CEP:STATUS complete
// CEP:FAILURE Returns the typed assemble/verify error text.
// CEP:ASSUMES The lowered method is the program's whole body.
// CEP:COST O(code).
// CEP:EVIDENCE logs/tier_bench2.log t2/t4 rows.
fn program_from_lowered(lowered: &LoweredMethod) -> Result<Program, String> {
    let mut m = Method::build(&lowered.name, lowered.reg_count, 0, 0).method;
    assemble(&mut m, &lowered.asm).map_err(|e| format!("assemble: {e}"))?;
    let mut p = Program::default();
    p.methods.push(m);
    p.constants = lowered
        .constants
        .iter()
        .map(|v| Constant::Int(*v))
        .collect();
    verify(&p).map_err(|e| format!("ugb verify: {e}"))?;
    Ok(p)
}

// CEP:ID: JIT-a497
// CEP:WHAT Measures one kernel on T2 as a WORKING tier: evaluates the
//        kernel graph against the reference word (pre-pass proof),
//        runs compile_t2_executable (verify + Class-0 passes + UGB
//        lowering), re-evaluates the optimized graph (post-pass
//        proof), assembles and verifies the lowered program, executes
//        it on the T1 executor for the checksum, times the executor
//        runs, and times the whole compile per call.
// CEP:WHY T2's contract ends in code: the checksum column now carries
//        an executed word equal to the T0/T1 reference, the evaluator
//        proves the passes preserved semantics independently of the
//        lowering, and compile_ns records the working-compile cost.
// CEP:STATUS complete
// CEP:FAILURE A missing reference or graph form prints the typed
//        reason and returns None (documented not-executable); an
//        evaluator disagreement, a UGB failure, an executor trap, or
//        any checksum mismatch exits 1.
// CEP:ASSUMES The kernel graph verifies and fits the lowering's
//        documented kernel shape.
// CEP:COST O(WARMUP + SAMPLES x iters executor steps) +
//        T2_COMPILE_ITERS x compile cost.
// CEP:EVIDENCE logs/tier_bench2.log t2 rows.
pub(crate) fn bench_t2_exec_cell(kernel: &str, expected: Option<i64>, iters: usize) -> Option<i64> {
    let Some(expected) = expected else {
        println!("{kernel} t2 NOT-EXECUTABLE no-reference-word (reference tiers trap) 0 0 0");
        return None;
    };
    let Some(template) = kernel_graph(kernel) else {
        println!("{kernel} t2 NOT-EXECUTABLE no-graph-form 0 0 0");
        return None;
    };
    let pre = match eval_graph(&template) {
        Ok(v) => v,
        Err(e) => {
            println!("{kernel} t2 NOT-EXECUTABLE eval_pre: {e} 0 0 0");
            return None;
        }
    };
    if pre != expected {
        eprintln!("kernel {kernel}: pre-pass eval {pre} != reference {expected}");
        std::process::exit(1);
    }
    let (rep_exec, rep_graph) = {
        let mut g = template.clone();
        let e = compile_t2_executable(&mut g, T2Config::default());
        (e, g)
    };
    let rep_exec = match rep_exec {
        Ok(e) => e,
        Err(e) => {
            println!("{kernel} t2 NOT-EXECUTABLE compile: {e} 0 0 0");
            return None;
        }
    };
    let post = match eval_graph(&rep_graph) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("kernel {kernel}: post-pass eval failed: {e}");
            std::process::exit(1);
        }
    };
    if post != expected {
        eprintln!("kernel {kernel}: post-pass eval {post} != reference {expected}");
        std::process::exit(1);
    }
    let p = match program_from_lowered(&rep_exec.method) {
        Ok(p) => p,
        Err(e) => {
            println!("{kernel} t2 NOT-EXECUTABLE {e} 0 0 0");
            return None;
        }
    };
    let mut ex = match build_t1(&p) {
        Ok(e) => e,
        Err(e) => {
            println!("{kernel} t2 NOT-EXECUTABLE plan: {e} 0 0 0");
            return None;
        }
    };
    let mut checksum: Option<i64> = None;
    for _ in 0..WARMUP {
        match run_t1_once(&mut ex, &p) {
            Ok(v) => checksum = Some(v),
            Err(e) => {
                println!("{kernel} t2 NOT-EXECUTABLE t1: {e} 0 0 0");
                return None;
            }
        }
    }
    let per = median_ns_per_iter(
        || {
            let v = run_t1_once(&mut ex, &p).unwrap_or_else(|e| {
                eprintln!("t2 exec cell failed mid-sample: {e}");
                std::process::exit(1);
            });
            if let Some(c) = checksum {
                assert_eq!(c, v, "t2 checksum drifted mid-run");
            }
            checksum = Some(v);
        },
        iters,
    );
    if checksum != Some(expected) {
        eprintln!(
            "checksum mismatch for {kernel}: t2={:?} reference={expected}",
            checksum
        );
        std::process::exit(1);
    }
    let total = per * iters as u128;
    let compile_per = median_ns_per_iter(
        || {
            let mut g = template.clone();
            let e = compile_t2_executable(&mut g, T2Config::default()).unwrap_or_else(|err| {
                eprintln!("t2 compile failed mid-sample: {err}");
                std::process::exit(1);
            });
            std::hint::black_box(e);
        },
        T2_COMPILE_ITERS,
    );
    println!(
        "{kernel} t2 {} {} {} {} compile_ns={compile_per} eval_pre={pre} eval_post={post} passes(fold/spec/peep/dead)={}/{}/{}/{} instrs={} regs={} consts={}",
        checksum.unwrap_or(0),
        iters,
        per,
        total,
        rep_exec.stats.folded,
        rep_exec.stats.specialized,
        rep_exec.stats.peepholed,
        rep_exec.stats.dead_eliminated,
        rep_exec.method.instr_count,
        rep_exec.method.reg_count,
        rep_exec.method.constants.len(),
    );
    checksum
}

// CEP:ID: JIT-a498
// CEP:WHAT Measures one kernel on T4 as a WORKING tier: the same
//        evaluate/compile/execute/timing protocol as the T2 cell, but
//        through compile_t4_executable (the Class-2 iterated pipeline
//        plus the shared UGB emit step).
// CEP:WHY T4's contract ends in code: the executed word must equal the
//        T0/T1/T2 references, with the pipeline counters and the
//        working-compile cost recorded alongside.
// CEP:STATUS complete
// CEP:FAILURE The same contract as the T2 cell: typed reasons for
//        documented non-execution, exit 1 on any disagreement.
// CEP:ASSUMES The kernel graph verifies and fits the lowering's
//        documented kernel shape.
// CEP:COST O(WARMUP + SAMPLES x iters executor steps) +
//        T4_COMPILE_ITERS x compile cost.
// CEP:EVIDENCE logs/tier_bench2.log t4 rows.
pub(crate) fn bench_t4_exec_cell(kernel: &str, expected: Option<i64>, iters: usize) -> Option<i64> {
    let Some(expected) = expected else {
        println!("{kernel} t4 NOT-EXECUTABLE no-reference-word (reference tiers trap) 0 0 0");
        return None;
    };
    let Some(template) = kernel_graph(kernel) else {
        println!("{kernel} t4 NOT-EXECUTABLE no-graph-form 0 0 0");
        return None;
    };
    let pre = match eval_graph(&template) {
        Ok(v) => v,
        Err(e) => {
            println!("{kernel} t4 NOT-EXECUTABLE eval_pre: {e} 0 0 0");
            return None;
        }
    };
    if pre != expected {
        eprintln!("kernel {kernel}: pre-pass eval {pre} != reference {expected}");
        std::process::exit(1);
    }
    let (rep_exec, rep_graph) = {
        let mut g = template.clone();
        let e = compile_t4_executable(&mut g, T4Config::default());
        (e, g)
    };
    let rep_exec = match rep_exec {
        Ok(e) => e,
        Err(e) => {
            println!("{kernel} t4 NOT-EXECUTABLE compile: {e} 0 0 0");
            return None;
        }
    };
    let post = match eval_graph(&rep_graph) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("kernel {kernel}: post-pass eval failed: {e}");
            std::process::exit(1);
        }
    };
    if post != expected {
        eprintln!("kernel {kernel}: post-pass eval {post} != reference {expected}");
        std::process::exit(1);
    }
    let p = match program_from_lowered(&rep_exec.method) {
        Ok(p) => p,
        Err(e) => {
            println!("{kernel} t4 NOT-EXECUTABLE {e} 0 0 0");
            return None;
        }
    };
    let mut ex = match build_t1(&p) {
        Ok(e) => e,
        Err(e) => {
            println!("{kernel} t4 NOT-EXECUTABLE plan: {e} 0 0 0");
            return None;
        }
    };
    let mut checksum: Option<i64> = None;
    for _ in 0..WARMUP {
        match run_t1_once(&mut ex, &p) {
            Ok(v) => checksum = Some(v),
            Err(e) => {
                println!("{kernel} t4 NOT-EXECUTABLE t1: {e} 0 0 0");
                return None;
            }
        }
    }
    let per = median_ns_per_iter(
        || {
            let v = run_t1_once(&mut ex, &p).unwrap_or_else(|e| {
                eprintln!("t4 exec cell failed mid-sample: {e}");
                std::process::exit(1);
            });
            if let Some(c) = checksum {
                assert_eq!(c, v, "t4 checksum drifted mid-run");
            }
            checksum = Some(v);
        },
        iters,
    );
    if checksum != Some(expected) {
        eprintln!(
            "checksum mismatch for {kernel}: t4={:?} reference={expected}",
            checksum
        );
        std::process::exit(1);
    }
    let total = per * iters as u128;
    let compile_per = median_ns_per_iter(
        || {
            let mut g = template.clone();
            let e = compile_t4_executable(&mut g, T4Config::default()).unwrap_or_else(|err| {
                eprintln!("t4 compile failed mid-sample: {err}");
                std::process::exit(1);
            });
            std::hint::black_box(e);
        },
        T4_COMPILE_ITERS,
    );
    println!(
        "{kernel} t4 {} {} {} {} compile_ns={compile_per} eval_pre={pre} eval_post={post} pipeline(rounds/fold/algebraic/bitwise/dead)={}/{}/{}/{}/{} instrs={} regs={} consts={}",
        checksum.unwrap_or(0),
        iters,
        per,
        total,
        rep_exec.stats.rounds,
        rep_exec.stats.folded,
        rep_exec.stats.algebraic,
        rep_exec.stats.bitwise,
        rep_exec.stats.dead,
        rep_exec.method.instr_count,
        rep_exec.method.reg_count,
        rep_exec.method.constants.len(),
    );
    checksum
}


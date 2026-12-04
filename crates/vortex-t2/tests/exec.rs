// CEP:FILE crates/vortex-t2/tests/exec.rs
// CEP:WHAT T2 executable-contract tests: the pinned kernel graphs
//        evaluate to the reference words, compile_t2_executable emits
//        UGB code that assembles, verifies, and produces the same words
//        on the T0 interpreter and the T1 executor, the redundant
//        kernel proves the rewrites are semantics-preserving, and
//        out-of-shape graphs are typed errors.
// CEP:WHY The tier's contract ends in working code: these tests are the
//        end-to-end evidence that T2 output executes, not just
//        rewrites (design 6.2 postcondition ⟦C_k⟧ = ⟦f⟧).
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE Failing assertions or a returned checksum differing from
//        its pin abort the test binary.
// CEP:ASSUMES Full-size kernel execution runs on T1 only here (the T0
//        interpreter at 10^7 iterations exceeds the debug-test budget);
//        the T0 path is covered on fib and the redundant kernel, and
//        the release bench runs every executing cell.
// CEP:COST O(trip counts); dominated by the T1 sum run (~10^6 iters).
// CEP:EVIDENCE cargo test -p vortex-t2; logs/tier_bench2.log

#![allow(clippy::expect_used, clippy::unwrap_used)]

//! T2 executable-contract test suite.

use vortex_runtime::{Heap, HeapConfig};
use vortex_t0::{Interp, Outcome};
use vortex_t1::{classify, plan_method, Executor};
use vortex_t2::kernel::{
    fib_graph, kernel_checksum, redundant_sum_graph, sum_graph, sumvar_graph, FIB_CHECKSUM,
    FIB_N, RSUM_CHECKSUM, RSUM_N, SUM_CHECKSUM, SUM_N, SUMVAR_CHECKSUM, SUMVAR_N,
};
use vortex_t2::{compile_t2_executable, eval_graph, LoweredMethod, T2Config, T2ExecError};
use vortex_ugb::{assemble, verify as verify_ugb, Constant, Method, Program};

/// Assembles and verifies a lowered method into a whole program.
// CEP:WHAT Turns the emit step's artifact into verified UGB.
// CEP:WHY The executable contract runs only verified code.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly or verification errors of the fixed
//        artifacts; that would be an emit-step bug.
// CEP:ASSUMES The lowered method is the program's whole body.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t2
fn assemble_program(lowered: &LoweredMethod) -> Program {
    let mut m = Method::build(&lowered.name, lowered.reg_count, 0, 0).method;
    assemble(&mut m, &lowered.asm).expect("assemble lowered method");
    let mut p = Program::default();
    p.methods.push(m);
    p.constants = lowered
        .constants
        .iter()
        .map(|v| Constant::Int(*v))
        .collect();
    verify_ugb(&p).expect("ugb verify lowered method");
    p
}

/// Runs a program on the T0 interpreter.
// CEP:WHAT Executes the artifact on the reference tier.
// CEP:WHY T0 is the semantic reference for every other tier.
// CEP:STATUS complete
// CEP:FAILURE Panics on a non-return outcome (a lowering bug).
// CEP:ASSUMES The program verifies.
// CEP:COST O(dynamic instructions).
// CEP:EVIDENCE cargo test -p vortex-t2
fn run_t0(p: &Program) -> i64 {
    let mut interp = Interp::new(p.clone());
    match interp.run(0, &[]) {
        Ok(Outcome::Returned(v)) => v.as_i64().expect("int result"),
        other => panic!("t0 non-return outcome: {other:?}"),
    }
}

/// Plans and runs a program on the T1 executor.
// CEP:WHAT Classifies, plans, installs, and executes.
// CEP:WHY T1 is the compiled-code path the tier installs into.
// CEP:STATUS complete
// CEP:FAILURE Panics on plan or trap errors (a lowering bug).
// CEP:ASSUMES The program verifies and classifies as stencil-covered.
// CEP:COST O(dynamic instructions).
// CEP:EVIDENCE cargo test -p vortex-t2
fn run_t1(p: &Program) -> i64 {
    let coverage = classify(p);
    let mut objects = Vec::new();
    for m in &coverage.compiled {
        objects.push(plan_method(p, *m).expect("plan lowered method"));
    }
    let mut ex = Executor::new();
    ex.install(objects, p.constants.clone());
    let mut heap = Heap::new(HeapConfig::default());
    ex.run(0, &[], &mut heap)
        .expect("t1 run")
        .as_i64()
        .expect("int result")
}

/// The kernel graphs evaluate to their pinned reference words before
/// any pass touches them.
// CEP:WHAT Evaluates sum, sumvar, fib, and the redundant kernel.
// CEP:WHY The pins come from the UGB kernel programs on T0/T1; the
//        graph forms must match them by construction.
// CEP:STATUS complete
// CEP:FAILURE A failing assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(trip counts).
// CEP:EVIDENCE cargo test -p vortex-t2
// CEP:ID: JIT-a489
#[test]
fn eval_matches_reference_pins() {
    assert_eq!(eval_graph(&sum_graph()).expect("eval sum"), SUM_CHECKSUM);
    assert_eq!(
        eval_graph(&sumvar_graph()).expect("eval sumvar"),
        SUMVAR_CHECKSUM
    );
    assert_eq!(eval_graph(&fib_graph()).expect("eval fib"), FIB_CHECKSUM);
    assert_eq!(
        eval_graph(&redundant_sum_graph()).expect("eval rsum"),
        RSUM_CHECKSUM
    );
    assert_eq!(kernel_checksum("sum"), Some(SUM_CHECKSUM));
    assert_eq!(kernel_checksum("parse"), None);
    // Sanity on the trip counts the pins encode.
    assert_eq!(SUM_N, 1_000_000);
    assert_eq!(SUMVAR_N, 10_000_000);
    assert_eq!(FIB_N, 30);
    assert_eq!(RSUM_N, 1_000);
}

/// The T2 executable path produces code that runs on T1 with the
/// reference word, and the post-pass graph still evaluates to it.
// CEP:WHAT Compiles the sum kernel, executes on T1, re-evaluates.
// CEP:WHY Compile-and-execute is the tier's working half.
// CEP:STATUS complete
// CEP:FAILURE A failing assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(|IR| passes + 10^6 executor steps).
// CEP:EVIDENCE cargo test -p vortex-t2
// CEP:ID: JIT-a490
#[test]
fn t2_executable_sum_runs_on_t1() {
    let mut g = sum_graph();
    let pre = eval_graph(&g).expect("pre eval");
    assert_eq!(pre, SUM_CHECKSUM);
    let exec = compile_t2_executable(&mut g, T2Config::default()).expect("compile");
    assert!(exec.method.instr_count > 0);
    assert!(exec.method.reg_count > 0);
    let post = eval_graph(&g).expect("post eval");
    assert_eq!(post, SUM_CHECKSUM, "passes preserved kernel semantics");
    let p = assemble_program(&exec.method);
    let word = run_t1(&p);
    assert_eq!(word, SUM_CHECKSUM, "T1 executed the lowered T2 output");
}

/// fib executes on BOTH tiers: the T0 interpreter and the T1 executor
/// agree with the recursive reference program's word.
// CEP:WHAT Compiles the iterative fib graph and runs it on T0 and T1.
// CEP:WHY The two-tier agreement is the strongest cross-tier evidence
//        the matrix contract defines.
// CEP:STATUS complete
// CEP:FAILURE A failing assert aborts the test binary.
// CEP:ASSUMES The iterative form is observationally equivalent to the
//        recursive reference (design 6.2).
// CEP:COST O(29 loop iterations on both tiers).
// CEP:EVIDENCE cargo test -p vortex-t2
// CEP:ID: JIT-a491
#[test]
fn t2_executable_fib_runs_on_t0_and_t1() {
    let mut g = fib_graph();
    let exec = compile_t2_executable(&mut g, T2Config::default()).expect("compile");
    assert_eq!(eval_graph(&g).expect("post eval"), FIB_CHECKSUM);
    let p = assemble_program(&exec.method);
    assert_eq!(run_t0(&p), FIB_CHECKSUM, "T0 executed the lowered output");
    assert_eq!(run_t1(&p), FIB_CHECKSUM, "T1 executed the lowered output");
}

/// The redundant kernel makes the peephole and DCE passes rewrite
/// inside a live loop; the rewrites preserve the reference word on both
/// executors and the evaluator.
// CEP:WHAT Compiles the redundant kernel, checks rewrites fired, and
//        verifies semantics three ways.
// CEP:WHY Pass application without a semantics proof is not "working".
// CEP:STATUS complete
// CEP:FAILURE A failing assert aborts the test binary.
// CEP:ASSUMES The x+0 and x*1 patterns trigger the peephole pass.
// CEP:COST O(10^3 loop iterations).
// CEP:EVIDENCE cargo test -p vortex-t2
// CEP:ID: JIT-a492
#[test]
fn t2_rewrites_inside_live_loop_preserve_semantics() {
    let mut g = redundant_sum_graph();
    let pre = eval_graph(&g).expect("pre eval");
    assert_eq!(pre, RSUM_CHECKSUM);
    let exec = compile_t2_executable(&mut g, T2Config::default()).expect("compile");
    assert!(
        exec.stats.peepholed >= 2,
        "x+0 and x*1 must rewire: {}",
        exec.stats.peepholed
    );
    assert!(
        exec.stats.dead_eliminated >= 1,
        "the orphaned multiply must die: {}",
        exec.stats.dead_eliminated
    );
    assert_eq!(eval_graph(&g).expect("post eval"), RSUM_CHECKSUM);
    let p = assemble_program(&exec.method);
    assert_eq!(run_t0(&p), RSUM_CHECKSUM);
    assert_eq!(run_t1(&p), RSUM_CHECKSUM);
}

/// A loop-free graph is outside the kernel shape and reports the typed
/// error, never a guess.
// CEP:WHAT Compiles a straight-line graph through the executable path.
// CEP:WHY Honest failures: unsupported shapes are errors, not partial
//        artifacts.
// CEP:STATUS complete
// CEP:FAILURE A failing assert aborts the test binary.
// CEP:ASSUMES A verified graph without an If is outside the contract.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-t2
// CEP:ID: JIT-a501
#[test]
fn straight_line_graph_is_a_typed_error() {
    let mut b = vortex_ir::Builder::new(1);
    let start = b.start(vec![]);
    let pre = b.insert(vortex_ir::Node {
        op: vortex_ir::Op::Region,
        ty: vortex_ir::Type::Ctrl,
        data: vec![],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: vortex_ir::EffectSet::PURE,
        fp: vortex_ir::FpSet::STRICT,
        footprint: 0,
    });
    let a = b.pure(vortex_ir::Op::ConstInt(2), vortex_ir::Type::Int64, vec![]);
    let c = b.pure(vortex_ir::Op::ConstInt(3), vortex_ir::Type::Int64, vec![]);
    let add = b.pure(vortex_ir::Op::IAdd, vortex_ir::Type::Int64, vec![a, c]);
    let exit = b.insert(vortex_ir::Node {
        op: vortex_ir::Op::Region,
        ty: vortex_ir::Type::Ctrl,
        data: vec![],
        ctrl: vec![pre],
        state: vec![],
        except: vec![],
        effects: vortex_ir::EffectSet::PURE,
        fp: vortex_ir::FpSet::STRICT,
        footprint: 0,
    });
    b.insert(vortex_ir::Node {
        op: vortex_ir::Op::Return,
        ty: vortex_ir::Type::Ctrl,
        data: vec![add],
        ctrl: vec![exit],
        state: vec![],
        except: vec![],
        effects: vortex_ir::EffectSet::PURE,
        fp: vortex_ir::FpSet::STRICT,
        footprint: 0,
    });
    let mut g = b.graph;
    assert!(vortex_ir::verify(&g).is_ok(), "fixture must verify");
    match compile_t2_executable(&mut g, T2Config::default()) {
        Err(T2ExecError::Shape(e)) => {
            let text = e.to_string();
            assert!(
                text.contains("If"),
                "typed reason names the missing-loop rule: {text}"
            );
        }
        other => panic!("expected a typed shape error, got {other:?}"),
    }
}

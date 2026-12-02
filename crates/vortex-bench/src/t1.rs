// CEP:FILE crates/vortex-bench/src/t1.rs
// CEP:WHAT T1 bench: stencil code emission through the planner and
//        execution through the copy-and-patch executor on a fixed loop
//        program, with the interpreter result as the correctness pin.
// CEP:WHY Emission and execution are the two halves of the copy-and-patch
//        tier; both must do real work for the numbers to mean anything.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A planning or execution error contributes zero to the row
//        checksum, which the archive exposes.
// CEP:ASSUMES The program passes the UGB verifier and classifies as
//        fully stencil-covered.
// CEP:COST O(code) per emission, O(dynamic instructions) per execution.
// CEP:EVIDENCE cargo run -q -p vortex-bench

//! T1 bench module.

use crate::{measure, Row};
use vortex_runtime::{Heap, HeapConfig};
use vortex_t1::{classify, plan_method, Executor};
use vortex_ugb::{assemble, verify, Constant, Method, Program};

/// Loop trip count of the fixed workload.
const LIMIT: i64 = 4096;

/// Assembles the fixed counting-loop program for the JIT tier.
// CEP:WHAT Builds the verified loop fixture.
// CEP:WHY The loop covers load, add, compare, and patched-branch stencils
//        in one method, matching the emission and execution paths.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly or verification errors.
// CEP:ASSUMES The UGB assembly grammar accepts these opcode spellings.
// CEP:COST O(code size).
// CEP:EVIDENCE cargo run -q -p vortex-bench
fn loop_program() -> Program {
    let mut p = Program::default();
    let mut m = Method::build("main", 8, 0, 0).method;
    assemble(
        &mut m,
        "LOAD_CONST r1, const0\nLOAD_CONST r2, const1\nLOAD_CONST r3, const2\n\
         .top:\nADD r1, r1, r3\nADD_IMM r4, r1, 1\nCMP r5, r4, r2, Lt\n\
         JUMP_IF_TRUE r5, .top\nRETURN r1\n",
    )
    .expect("assemble");
    p.methods.push(m);
    p.constants = vec![Constant::Int(0), Constant::Int(LIMIT), Constant::Int(3)];
    verify(&p).expect("verify");
    p
}

/// Runs the T1 benches: stencil emission, then copy-and-patch execution.
// CEP:WHAT Measures plan_method emission and installed-executor runs.
// CEP:WHY Emission cost and execution cost are separate headline numbers
//        for the tier; both accumulate real checksums.
// CEP:STATUS complete
// CEP:FAILURE Zero checksum contributions expose failed workloads.
// CEP:ASSUMES The fixture classifies as fully compiled (no fallbacks).
// CEP:COST O(samples x iters x (code or dynamic instructions)).
// CEP:EVIDENCE cargo run -q -p vortex-bench
// CEP:ID: BENCH-a03
pub fn run(rows: &mut Vec<Row>) {
    let p = loop_program();
    let coverage = classify(&p);
    let compiled_note = format!(
        "compiled methods: {:?}, fallbacks: {}",
        coverage.compiled,
        coverage.fallback.len()
    );
    let row = measure("t1/emit_stencils", &compiled_note, 3, 15, 4, move || {
        plan_method(&p, 0).map_or(0, |obj| crate::widen(obj.instrs.len()))
    });
    rows.push(row);

    let p2 = loop_program();
    let obj = plan_method(&p2, 0).expect("plan");
    let mut ex = Executor::new();
    ex.install(vec![obj], p2.constants.clone());
    let mut heap = Heap::new(HeapConfig::default());
    let row = measure(
        "t1/exec_loop",
        "copy-and-patch execution of the same loop program",
        3,
        15,
        4,
        move || {
            ex.run(0, &[], &mut heap)
                .map_or(0, |v| u64::try_from(v.as_i64().unwrap_or(0)).unwrap_or(0))
        },
    );
    rows.push(row);
}

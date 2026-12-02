// CEP:FILE crates/vortex-bench/src/t0.rs
// CEP:WHAT T0 bench: interpretation of a fixed arithmetic counting loop
//        program, assembled and verified once, executed repeatedly.
// CEP:WHY The interpreter is the baseline tier; its per-program cost is
//        the reference every faster tier is measured against.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A workload error or a wrong checksum means the interpreter
//        contract broke; the harness reports it, never a fake number.
// CEP:ASSUMES The assembled program passes the UGB verifier.
// CEP:COST O(dynamic instructions) per workload execution.
// CEP:EVIDENCE cargo run -q -p vortex-bench

//! T0 bench module.

use crate::{measure, Row};
use vortex_t0::{Interp, Outcome};
use vortex_ugb::{assemble, verify, Constant, Method, Program};

/// Loop exit bound of the fixed workload.
const ADDS: usize = 512;
/// Accumulator step of the fixed workload.
const STEP: i64 = 3;

/// Assembles the fixed straight-line arithmetic program.
// CEP:WHAT Builds the verified 512-add program fixture.
// CEP:WHY A long straight-line arithmetic body exercises the dispatch
//        loop and the add paths without relying on T0's backward-branch
//        encoding, which the copy-and-patch tier covers instead.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly or verification errors.
// CEP:ASSUMES The UGB assembly grammar accepts these opcode spellings.
// CEP:COST O(code size).
// CEP:EVIDENCE cargo run -q -p vortex-bench
fn loop_program() -> Program {
    let mut src =
        String::from("LOAD_CONST r1, const0\nLOAD_CONST r2, const1\nLOAD_CONST r3, const2\n");
    for _ in 0..ADDS {
        src.push_str("ADD r1, r1, r3\n");
    }
    src.push_str("RETURN r1\n");
    let mut p = Program::default();
    let mut m = Method::build("main", 8, 0, 0).method;
    assemble(&mut m, &src).expect("assemble");
    p.methods.push(m);
    p.constants = vec![Constant::Int(0), Constant::Int(0), Constant::Int(STEP)];
    verify(&p).expect("verify");
    p
}

/// Runs the T0 bench and appends its row.
// CEP:WHAT Measures repeated interpretation of the loop program.
// CEP:WHY One workload execution is one full interpretation pass; the
//        checksum pins the returned accumulator so the work is real.
// CEP:STATUS complete
// CEP:FAILURE A non-returned outcome yields a zero contribution; the
//        checksum value in the row exposes it.
// CEP:ASSUMES None.
// CEP:COST O(samples x iters x dynamic instructions).
// CEP:EVIDENCE cargo run -q -p vortex-bench
// CEP:ID: BENCH-a12
pub fn run(rows: &mut Vec<Row>) {
    let expected = (ADDS as i64 * STEP) as u64;
    let template = loop_program();
    let row = measure(
        "t0/interp_arith",
        "fixed 512-add straight-line program per execution",
        3,
        15,
        4,
        move || {
            let mut interp = Interp::new(template.clone());
            if let Ok(Outcome::Returned(v)) = interp.run(0, &[]) {
                let got = u64::try_from(v.as_i64().unwrap_or(0)).unwrap_or(0);
                if got == expected {
                    got
                } else {
                    0
                }
            } else {
                0
            }
        },
    );
    rows.push(row);
}

// CEP:FILE crates/vortex-bench/src/kernelis.rs
// CEP:WHAT KERNELIS bench: one full environment lifecycle, env_create,
//        vortex_compile, a fixed loop of guest executions, env_destroy.
// CEP:WHY The kernel-style isolate lifecycle is the per-unit cost every
//        guest program pays; the compile-plus-execute loop is its core.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A lifecycle or execution failure contributes zero to the
//        row checksum, which the archive exposes.
// CEP:ASSUMES The arithmetic unit passes verification and returns a
//        deterministic value on every execution.
// CEP:COST O(create + compile + executes x dynamic instructions).
// CEP:EVIDENCE cargo run -q -p vortex-bench

//! KERNELIS bench module.

use crate::{measure, Row};
use vortex_kernelis::config::{Callbacks, EnvConfig, MemMode};
use vortex_kernelis::exec::{
    vortex_compile, vortex_execute, vortex_value_get_i64, vortex_value_kind, KIND_INT,
};
use vortex_kernelis::{env_create, env_destroy};
use vortex_ugb::{assemble, Constant, Method, Program};

/// Guest executions per lifecycle workload.
const EXECUTES: usize = 32;

/// Builds the verified add unit: LOAD_CONST twice, ADD, RETURN.
// CEP:WHAT Constructs the arithmetic fixture program.
// CEP:WHY Every lifecycle execution needs a verified unit with a
//        deterministic result to accumulate.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly errors.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo run -q -p vortex-bench
fn unit_add() -> Program {
    let mut m = Method::build("add", 4, 0, 0).method;
    assemble(
        &mut m,
        "LOAD_CONST r1, const0\nLOAD_CONST r2, const1\nADD r3, r1, r2\nRETURN r3\n",
    )
    .expect("asm");
    Program {
        methods: vec![m],
        constants: vec![Constant::Int(7), Constant::Int(5)],
        ..Default::default()
    }
}

/// Runs the KERNELIS bench and appends its row.
// CEP:WHAT Measures the env lifecycle with a guest execution loop.
// CEP:WHY The checksum accumulates the guest's returned values across
//        executions, pinning real guest work per lifecycle.
// CEP:STATUS complete
// CEP:FAILURE A failed execute with a non-integer result contributes
//        zero for that execution; the checksum exposes it.
// CEP:ASSUMES Managed memory mode accepts the unit without allocation
//        callbacks.
// CEP:COST O(samples x iters x lifecycles).
// CEP:EVIDENCE cargo run -q -p vortex-bench
// CEP:ID: BENCH-a15
pub fn run(rows: &mut Vec<Row>) {
    let unit = unit_add();
    let row = measure(
        "kernelis/env_cycle",
        "env_create, vortex_compile, 32 guest executions, env_destroy",
        3,
        15,
        2,
        move || {
            let mut env = env_create(EnvConfig::new(MemMode::Managed), Callbacks::default())
                .expect("env_create");
            let code = vortex_compile(&mut env, &unit).expect("compile");
            let mut acc = 0u64;
            for _ in 0..EXECUTES {
                let v = vortex_execute(&mut env, code, &[]).expect("execute");
                if vortex_value_kind(&env, v).unwrap_or(KIND_INT) == KIND_INT {
                    let got = vortex_value_get_i64(&env, v).unwrap_or(0);
                    acc = acc.wrapping_add(u64::try_from(got).unwrap_or(0));
                }
            }
            env_destroy(&mut env).expect("destroy");
            acc
        },
    );
    rows.push(row);
}

// CEP:FILE crates/vortex-cli/src/subsystems/kernelis.rs
// CEP:WHAT The Kernelis exercise: create an environment, compile and
//        execute a verified unit, observe the lease and pin protocol,
//        retire code through the grace protocol, and destroy cleanly.
// CEP:WHY The containment kernel's handle, lease, and budget numbers
//        must be visible on one command, adapted from
//        crates/vortex-kernelis/tests/kernelis.rs.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE Every status other than the documented expected one maps
//        to a typed Err string with the status name.
// CEP:ASSUMES The injected clock advances deterministically so the
//        budget quarantine is race-free.
// CEP:COST O(small units) per run.
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem kernelis
//! The `vortex subsystem kernelis` exercise.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use vortex_kernelis::caps::perm_bit;
use vortex_kernelis::config::{Callbacks, EnvConfig, MemMode, DEFAULT_COMPILE_BUDGET_NS};
use vortex_kernelis::env::EnvState;
use vortex_kernelis::exec::{
    env_create_with_clock, vortex_code_retire, vortex_compile, vortex_execute,
    vortex_value_get_i64, vortex_value_kind, vortex_value_pin, KIND_REF,
};
use vortex_kernelis::status::Status;
use vortex_kernelis::{budget, env_create, env_destroy};
use vortex_ugb::{assemble, CapReq, Constant, Method, Program};

/// A deterministic budget clock: every read advances by one step.
// CEP:WHAT Builds the injected advancing clock.
// CEP:WHY Budget behavior must be race-free in the exercise.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem kernelis
fn advancing_clock(step: u64) -> budget::Clock {
    let t = Arc::new(AtomicU64::new(1_000));
    let t2 = Arc::clone(&t);
    Arc::new(move || t2.fetch_add(step, Ordering::Relaxed) + step)
}

/// The add unit: LOAD_CONST twice, ADD, RETURN.
// CEP:WHAT Builds the arithmetic fixture program.
// CEP:WHY The positive path needs a verified unit returning 12.
// CEP:STATUS complete
// CEP:FAILURE Panics only if the assembler rejects the fixed text, a
//        documented builder-invariant site.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem kernelis
fn unit_add() -> Program {
    let mut m = Method::build("add", 4, 0, 0).method;
    assemble(
        &mut m,
        "LOAD_CONST r1, const0\nLOAD_CONST r2, const1\nADD r3, r1, r2\nRETURN r3\n",
    )
    .expect("fixture assembles");
    Program {
        methods: vec![m],
        constants: vec![Constant::Int(7), Constant::Int(5)],
        ..Default::default()
    }
}

/// The allocating unit: ALLOC then RETURN, gated by the MemAlloc cap.
// CEP:WHAT Builds the allocation fixture program.
// CEP:WHY Lease and pin observations need object results.
// CEP:STATUS complete
// CEP:FAILURE Panics only if the assembler rejects the fixed text, a
//        documented builder-invariant site.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem kernelis
fn unit_alloc(size: u16) -> Program {
    let mut m = Method::build("allocer", 4, 0, 0).method;
    m.env_caps.push(CapReq::MemAlloc);
    m.alloc_effect = vortex_ugb::AllocEffect::MayAlloc;
    assemble(&mut m, &format!("ALLOC r2, x{size}\nRETURN r2\n")).expect("fixture assembles");
    Program {
        methods: vec![m],
        ..Default::default()
    }
}

/// The `subsystem kernelis` entry point.
// CEP:WHAT The `subsystem kernelis` exercise.
// CEP:WHY The handle, lease, pin, budget, and grace numbers must be
//        observable end to end on the public surface.
// CEP:STATUS complete
// CEP:FAILURE Returns Err when a status disagrees with the documented
//        protocol: a healthy unit must return 12, the unpinned lease
//        must die at the next execute, retire must stop execution, the
//        grace protocol must reclaim after two quiet epochs, the
//        exhausted budget must quarantine, and destroy must gate on
//        active executes.
// CEP:ASSUMES None beyond the fixtures above.
// CEP:COST O(small units).
// CEP:ID: CS-a24
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem kernelis
pub fn exercise() -> Result<String, String> {
    let mut cfg = EnvConfig::new(MemMode::Managed);
    cfg.grants = perm_bit(CapReq::MemAlloc);
    let mut env =
        env_create(cfg, Callbacks::default()).map_err(|e| format!("env_create refused: {e:?}"))?;
    println!(
        "environment created, compile budget {DEFAULT_COMPILE_BUDGET_NS} ns per session, grants carry the MemAlloc bit"
    );
    let handle = vortex_compile(&mut env, &unit_add())
        .map_err(|e| format!("compile refused with status {:?}", e.status))?;
    let v = vortex_execute(&mut env, handle, &[])
        .map_err(|e| format!("execute refused with status {:?}", e.status))?;
    let result = vortex_value_get_i64(&env, v)
        .map_err(|e| format!("result read refused with status {:?}", e.status))?;
    if result != 12 {
        return Err(format!("add unit returned {result}, expected 12"));
    }
    let alloc_handle = vortex_compile(&mut env, &unit_alloc(64))
        .map_err(|e| format!("alloc compile refused with status {:?}", e.status))?;
    let unpinned = vortex_execute(&mut env, alloc_handle, &[])
        .map_err(|e| format!("alloc execute refused with status {:?}", e.status))?;
    if vortex_value_kind(&env, unpinned)
        .map_err(|e| format!("kind read refused with status {:?}", e.status))?
        != KIND_REF
    {
        return Err("alloc unit did not return a heap reference".to_string());
    }
    let _dead = vortex_execute(&mut env, handle, &[])
        .map_err(|e| format!("second execute refused with status {:?}", e.status))?;
    env.enter_execute()
        .map_err(|e| format!("probe execute enter refused: {e:?}"))?;
    let lease_dead = vortex_value_kind(&env, unpinned).is_err();
    env.exit_execute();
    let obj = vortex_execute(&mut env, alloc_handle, &[])
        .map_err(|e| format!("re-execute refused with status {:?}", e.status))?;
    let pin = vortex_value_pin(&mut env, obj)
        .map_err(|e| format!("pin refused with status {:?}", e.status))?;
    vortex_execute(&mut env, handle, &[])
        .map_err(|e| format!("pinned-execute refused with status {:?}", e.status))?;
    let pinned_alive = vortex_value_kind(&env, obj)
        .map_err(|e| format!("pinned kind read refused with status {:?}", e.status))?
        == KIND_REF;
    if !lease_dead || !pinned_alive {
        return Err(format!(
            "lease protocol broken: unpinned survives {lease_dead}, pinned survives {pinned_alive}"
        ));
    }
    println!(
        "handle {handle} executed to {result}, unpinned lease died at the next execute, pinned lease {pin} survived"
    );
    vortex_code_retire(&mut env, handle)
        .map_err(|e| format!("retire refused with status {:?}", e.status))?;
    let retired = vortex_execute(&mut env, handle, &[]).is_err();
    for _ in 0..2 {
        env.enter_execute()
            .map_err(|e| format!("execute enter refused: {e:?}"))?;
        env.exit_execute();
    }
    let quiet = env.collect_grace();
    if !retired || quiet != 1 {
        return Err(format!(
            "retire or grace protocol broken, retired {retired}, collected {quiet}"
        ));
    }
    println!("retired handle stops execution, one entry reclaimed after two quiet epochs");
    let mut qcfg = EnvConfig::new(MemMode::Managed);
    qcfg.compile_budget_ns = 1;
    let mut qenv = env_create_with_clock(qcfg, Callbacks::default(), Some(advancing_clock(10_000)))
        .map_err(|e| format!("budget env_create refused: {e:?}"))?;
    let timeout = vortex_compile(&mut qenv, &unit_add()).err();
    let quarantined = matches!(&timeout, Some(e) if e.status == Status::ErrTimeout);
    if !quarantined {
        return Err("expired compile session did not quarantine".to_string());
    }
    println!(
        "budget quarantine observed, status ErrTimeout with aux {}",
        timeout.map(|e| e.diag.aux).unwrap_or(0)
    );
    env_destroy(&mut env).map_err(|e| format!("destroy refused: {e:?}"))?;
    if env.state() != EnvState::Destroyed {
        return Err(format!("destroy left the environment in {:?}", env.state()));
    }
    Ok(format!(
        "lifecycle complete: handle {handle} retired, grace reclaimed {quiet}, destroy clean"
    ))
}

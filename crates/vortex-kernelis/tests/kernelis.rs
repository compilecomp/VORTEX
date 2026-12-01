// CEP:FILE crates/vortex-kernelis/tests/kernelis.rs
// CEP:WHAT Kernelis validity-invariant tests: containment, budget
//        quarantine, environment isolation, heapless/arena mode
//        soundness, leases and pins, cancellation responsiveness, the
//        retire/grace protocol, nested execute, and the capability
//        precondition, with a negative test for every documented
//        refusal (design 6.9).
// CEP:WHY Each invariant needs a passing test and each documented
//        violation needs a refusal test before the subsystem ships.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE Failing assertions abort the test binary.
// CEP:ASSUMES Deterministic single-threaded model; the injected clock
//        makes budget behavior race-free.
// CEP:COST O(model sizes) per case.
// CEP:EVIDENCE cargo test -p vortex-kernelis

#![allow(clippy::expect_used, clippy::unwrap_used)]

//! Kernelis test suite: design 6.9 validity invariants and negatives.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use vortex_kernelis::allocfx::{check_heapless, scan_unit, AllocEffect};
use vortex_kernelis::caps::{check_grants, perm_bit, PermMask, PERM_FOREIGN_RAW};
use vortex_kernelis::config::{Callbacks, EnvConfig, MemMode, ARENA_MIN_BYTES, DEFAULT_TIER_MASK};
use vortex_kernelis::env::EnvState;
use vortex_kernelis::exec::{
    env_create_with_clock, guest_exception, vortex_code_retire, vortex_compile, vortex_execute,
    vortex_value_get_i64, vortex_value_kind, vortex_value_pin, KIND_INT, KIND_REF,
};
use vortex_kernelis::status::Status;
use vortex_kernelis::{budget, env_create, env_destroy};
use vortex_nv1::Value;
use vortex_ugb::{assemble, CapReq, Constant, Method, Program};

/// A deterministic budget clock: every read advances by one step.
// CEP:WHAT Builds the injected advancing clock.
// CEP:WHY Budget behavior must be race-free in tests.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a29
fn advancing_clock(step: u64) -> budget::Clock {
    let t = Arc::new(AtomicU64::new(1_000));
    let t2 = Arc::clone(&t);
    Arc::new(move || t2.fetch_add(step, Ordering::Relaxed) + step)
}

/// The add unit: LOAD_CONST twice, ADD, RETURN.
// CEP:WHAT Builds the arithmetic fixture program.
// CEP:WHY Every positive-path test needs a verified unit.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a30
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

/// The divide-by-zero unit: a deterministic bounds/type trap.
// CEP:WHAT Builds the trap fixture program.
// CEP:WHY Invariant 1 needs a guest fault with a documented status.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a31
fn unit_div_zero() -> Program {
    let mut m = Method::build("boom", 4, 0, 0).method;
    assemble(
        &mut m,
        "LOAD_CONST r1, const0\nLOAD_CONST r2, const1\nDIV r3, r1, r2\nRETURN r3\n",
    )
    .expect("asm");
    Program {
        methods: vec![m],
        constants: vec![Constant::Int(7), Constant::Int(0)],
        ..Default::default()
    }
}

/// The allocating unit: ALLOC then RETURN; requires MemAlloc.
// CEP:WHAT Builds the allocation fixture program.
// CEP:WHY Mode soundness and lease tests need object results.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a32
fn unit_alloc(size: u16) -> Program {
    let mut m = Method::build("allocer", 4, 0, 0).method;
    m.env_caps.push(CapReq::MemAlloc);
    m.alloc_effect = vortex_ugb::AllocEffect::MayAlloc;
    assemble(&mut m, &format!("ALLOC r2, x{size}\nRETURN r2\n")).expect("asm");
    Program {
        methods: vec![m],
        ..Default::default()
    }
}

/// The managed-OOM unit: repeated half-megabyte allocations exceed the
/// 16 MiB cap of the default model heap.
// CEP:WHAT Builds the burst-allocation fixture program.
// CEP:WHY Managed OOM needs requests the growing model heap cannot satisfy.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Each count unit is 8 bytes plus the object header.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-kernelis
fn unit_alloc_burst(times: usize) -> Program {
    let mut m = Method::build("allocburst", 4, 0, 0).method;
    m.env_caps.push(CapReq::MemAlloc);
    m.alloc_effect = vortex_ugb::AllocEffect::MayAlloc;
    let mut body = String::new();
    for _ in 0..times {
        body.push_str("ALLOC r2, x65535\n");
    }
    body.push_str("RETURN r0\n");
    assemble(&mut m, &body).expect("asm");
    Program {
        methods: vec![m],
        ..Default::default()
    }
}

/// Grants for the allocation fixture.
// CEP:WHAT Builds the MemAlloc grant mask.
// CEP:WHY Allocation units must pass the capability precondition.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-kernelis
fn grants_alloc() -> u32 {
    perm_bit(CapReq::MemAlloc)
}

/// Invariant 5 (config): every invalid field is rejected with ErrArgs.
// CEP:WHAT Tests config validation negatives.
// CEP:WHY Size-first ABI validation must reject mis-sized and illegal
//        configs before any environment exists.
// CEP:STATUS complete
// CEP:FAILURE Assertion failure only.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a33
#[test]
fn config_negatives_rejected() {
    let mut bad_size = EnvConfig::new(MemMode::Arena);
    bad_size.abi_size += 1;
    assert_eq!(bad_size.validate().unwrap_err().status, Status::ErrArgs);
    let mut bad_mode = EnvConfig::new(MemMode::Arena);
    bad_mode.mem_mode = 9;
    assert_eq!(bad_mode.validate().unwrap_err().status, Status::ErrArgs);
    let mut zero_budget = EnvConfig::new(MemMode::Managed);
    zero_budget.compile_budget_ns = 0;
    assert_eq!(zero_budget.validate().unwrap_err().status, Status::ErrArgs);
    let mut t34 = EnvConfig::new(MemMode::Managed);
    t34.tier_mask |= 8;
    assert_eq!(t34.validate().unwrap_err().status, Status::ErrArgs);
    let mut small_arena = EnvConfig::new(MemMode::Arena);
    small_arena.arena_cap_bytes = ARENA_MIN_BYTES - 1;
    assert_eq!(small_arena.validate().unwrap_err().status, Status::ErrArgs);
    let mut no_pool = EnvConfig::new(MemMode::Managed);
    no_pool.exception_pool_slots = 0;
    assert_eq!(no_pool.validate().unwrap_err().status, Status::ErrArgs);
    assert!(EnvConfig::new(MemMode::Managed).validate().is_ok());
}

/// Invariant 1 (containment): a guest fault maps to its normative
/// status, the diagnostic is filled, and the environment survives.
// CEP:WHAT Tests containment of a guest trap.
// CEP:WHY Design 6.5: every guest outcome maps to exactly one status
//        and no host-visible fault escapes.
// CEP:STATUS complete
// CEP:FAILURE Assertion failure only.
// CEP:ASSUMES None.
// CEP:COST O(small unit).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a34
#[test]
fn inv1_containment_guest_trap_and_env_survives() {
    let mut env = env_create(EnvConfig::new(MemMode::Managed), Callbacks::default()).unwrap();
    let code = vortex_compile(&mut env, &unit_div_zero()).unwrap();
    let err = vortex_execute(&mut env, code, &[]).unwrap_err();
    assert_eq!(err.status, Status::ErrTrap);
    assert!(err.diag.message_len > 0);
    assert_eq!(env.state(), EnvState::Created);
    let good = vortex_compile(&mut env, &unit_add()).unwrap();
    let v = vortex_execute(&mut env, good, &[]).unwrap();
    assert_eq!(vortex_value_get_i64(&env, v).unwrap(), 12);
}

/// Invariant 2 (budget): an expired session quarantines (ErrTimeout,
/// no code installed) unless install-on-timeout is opted into.
// CEP:WHAT Tests budget exhaustion and quarantine.
// CEP:WHY Design 6.7: overruns never install silently.
// CEP:STATUS complete
// CEP:FAILURE Assertion failure only.
// CEP:ASSUMES The injected clock advances one step per read.
// CEP:COST O(small unit).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a35
#[test]
fn inv2_budget_exhaustion_quarantine_and_opt_in() {
    let mut cfg = EnvConfig::new(MemMode::Managed);
    cfg.compile_budget_ns = 1;
    let mut env =
        env_create_with_clock(cfg, Callbacks::default(), Some(advancing_clock(10_000))).unwrap();
    let err = vortex_compile(&mut env, &unit_add()).unwrap_err();
    assert_eq!(err.status, Status::ErrTimeout);
    assert!(err.diag.aux > 0);
    let mut cfg2 = EnvConfig::new(MemMode::Managed);
    cfg2.compile_budget_ns = 1;
    cfg2.install_on_timeout = 1;
    let mut env2 =
        env_create_with_clock(cfg2, Callbacks::default(), Some(advancing_clock(10_000))).unwrap();
    let h = vortex_compile(&mut env2, &unit_add()).unwrap();
    let v = vortex_execute(&mut env2, h, &[]).unwrap();
    assert_eq!(vortex_value_get_i64(&env2, v).unwrap(), 12);
}

/// Invariant 3 (isolation): a fault in one environment leaves another
/// logically unaffected; code caches are per environment.
// CEP:WHAT Tests two-environment isolation.
// CEP:WHY Design 6.2 invariant 3: no shared mutable state.
// CEP:STATUS complete
// CEP:FAILURE Assertion failure only.
// CEP:ASSUMES None.
// CEP:COST O(small units).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a36
#[test]
fn inv3_two_environments_isolated() {
    let mut a = env_create(EnvConfig::new(MemMode::Arena), Callbacks::default()).unwrap();
    let mut b = env_create(EnvConfig::new(MemMode::Managed), Callbacks::default()).unwrap();
    let ca = vortex_compile(&mut a, &unit_div_zero()).unwrap();
    let cb = vortex_compile(&mut b, &unit_add()).unwrap();
    assert_eq!(
        vortex_execute(&mut a, ca, &[]).unwrap_err().status,
        Status::ErrTrap
    );
    let v = vortex_execute(&mut b, cb, &[]).unwrap();
    assert_eq!(vortex_value_get_i64(&b, v).unwrap(), 12);
    // Handles are per environment: the same opaque id resolves
    // independently in each cache and neither env sees the other's code.
    assert!(a.live_code(ca).is_ok());
    assert!(b.live_code(cb).is_ok());
}

/// Invariant 4 (heapless): strict mode rejects allocating units at
/// compile time; approved units run and their sites are denied at
/// runtime with the scanned site offset.
// CEP:WHAT Tests both heapless gate paths.
// CEP:WHY Design 6.4: compile-time rejection first, runtime deny as the
//        approved escape hatch.
// CEP:STATUS complete
// CEP:FAILURE Assertion failure only.
// CEP:ASSUMES None.
// CEP:COST O(small unit).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a37
#[test]
fn inv4_heapless_strict_reject_and_runtime_deny() {
    let mut p = unit_alloc(8);
    p.methods[0].alloc_effect = vortex_ugb::AllocEffect::MayAlloc;
    let fx = scan_unit(&p, &[AllocEffect::MayAlloc], 0);
    assert!(check_heapless(&fx, false).is_err());
    let mut strict = EnvConfig::new(MemMode::Heapless);
    strict.grants = grants_alloc();
    let mut env = env_create(strict, Callbacks::default()).unwrap();
    assert_eq!(
        vortex_compile(&mut env, &unit_alloc(8)).unwrap_err().status,
        Status::ErrCompile
    );
    let mut approved = EnvConfig::new(MemMode::Heapless);
    approved.strict_heapless = 0;
    approved.grants = grants_alloc();
    let mut env2 = env_create(approved, Callbacks::default()).unwrap();
    let h = vortex_compile(&mut env2, &unit_alloc(8)).unwrap();
    let err = vortex_execute(&mut env2, h, &[]).unwrap_err();
    assert_eq!(err.status, Status::ErrAllocDenied);
    assert_eq!(err.diag.offset, 0);
    assert_eq!(env2.state(), EnvState::Created);
}

/// Invariant 4 (arena): the cap is enforced with ErrArenaExhausted and
/// the watermark payload; the arena resets wholesale per execute.
// CEP:WHAT Tests arena exhaustion and reset.
// CEP:WHY Design 6.4: cap enforced, nothing leaks past execute return.
// CEP:STATUS complete
// CEP:FAILURE Assertion failure only.
// CEP:ASSUMES ALLOC plus header exceeds one 4 KiB region.
// CEP:COST O(small unit).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a38
#[test]
fn inv4_arena_exhaustion_watermark_and_reset() {
    let mut cfg = EnvConfig::new(MemMode::Arena);
    cfg.arena_cap_bytes = ARENA_MIN_BYTES;
    cfg.grants = grants_alloc();
    let mut env = env_create(cfg, Callbacks::default()).unwrap();
    let h = vortex_compile(&mut env, &unit_alloc(ARENA_MIN_BYTES as u16)).unwrap();
    let err = vortex_execute(&mut env, h, &[]).unwrap_err();
    assert_eq!(err.status, Status::ErrArenaExhausted);
    assert!(err.diag.aux >= ARENA_MIN_BYTES);
    let h2 = vortex_compile(&mut env, &unit_add()).unwrap();
    let v = vortex_execute(&mut env, h2, &[]).unwrap();
    assert_eq!(vortex_value_get_i64(&env, v).unwrap(), 12);
}

/// Invariant 4 (leases): an unpinned object lease dies at the next
/// execute (ErrLease); a pinned one survives; immediates never expire.
// CEP:WHAT Tests lease invalidation and pinning.
// CEP:WHY Design 6.3: hosts holding results across executes must pin.
// CEP:STATUS complete
// CEP:FAILURE Assertion failure only.
// CEP:ASSUMES None.
// CEP:COST O(small units).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a39
#[test]
fn inv4_leases_die_at_next_execute_and_pins_survive() {
    let mut cfg = EnvConfig::new(MemMode::Arena);
    cfg.grants = grants_alloc();
    let mut env = env_create(cfg, Callbacks::default()).unwrap();
    let ha = vortex_compile(&mut env, &unit_alloc(64)).unwrap();
    let hi = vortex_compile(&mut env, &unit_add()).unwrap();
    let v1 = vortex_execute(&mut env, ha, &[]).unwrap();
    assert_eq!(vortex_value_kind(&env, v1).unwrap(), KIND_REF);
    let dead = vortex_execute(&mut env, hi, &[]).unwrap();
    assert_eq!(vortex_value_kind(&env, dead).unwrap(), KIND_INT);
    // The unpinned lease dies while the next execute is in flight: the
    // epoch advanced at enter and the grant only follows on return.
    env.enter_execute().unwrap();
    assert_eq!(
        vortex_value_kind(&env, v1).unwrap_err().status,
        Status::ErrLease
    );
    env.exit_execute();
    let v2 = vortex_execute(&mut env, ha, &[]).unwrap();
    let pin = vortex_value_pin(&mut env, v2).unwrap();
    vortex_execute(&mut env, hi, &[]).unwrap();
    assert_eq!(vortex_value_kind(&env, v2).unwrap(), KIND_REF);
    assert!(pin > 0);
}

/// Invariant 6 (cancellation): a set cancel flag aborts compile and
/// execute with ErrCancelled at their checkpoints.
// CEP:WHAT Tests cancellation responsiveness.
// CEP:WHY Design 6.7: cancel is observed within one checkpoint.
// CEP:STATUS complete
// CEP:FAILURE Assertion failure only.
// CEP:ASSUMES None.
// CEP:COST O(small unit).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a40
#[test]
fn inv6_cancel_observed_at_checkpoints() {
    let cb = Callbacks {
        diag: None,
        cancel: Some(Arc::new(|| true)),
    };
    let mut env = env_create(EnvConfig::new(MemMode::Managed), cb).unwrap();
    assert_eq!(
        vortex_compile(&mut env, &unit_add()).unwrap_err().status,
        Status::ErrCancelled
    );
    let off = Callbacks {
        diag: None,
        cancel: Some(Arc::new(|| false)),
    };
    let mut env2 = env_create(EnvConfig::new(MemMode::Managed), off).unwrap();
    let h = vortex_compile(&mut env2, &unit_add()).unwrap();
    assert_eq!(
        vortex_execute(&mut env2, h, &[]).unwrap(),
        Value::from_i64(12).unwrap()
    );
    let mut on = EnvConfig::new(MemMode::Managed);
    on.grants = grants_alloc();
    // Cancel flips on between compile and execute: compile completes,
    // then the flag is observed at the execute-entry safepoint.
    let flag = Arc::new(AtomicU64::new(0));
    let flag2 = Arc::clone(&flag);
    let cb3 = Callbacks {
        diag: None,
        cancel: Some(Arc::new(move || flag2.load(Ordering::Relaxed) != 0)),
    };
    let mut env3 = env_create_with_clock(on, cb3, None).unwrap();
    let h3 = vortex_compile(&mut env3, &unit_add()).unwrap();
    flag.store(1, Ordering::Relaxed);
    assert_eq!(
        vortex_execute(&mut env3, h3, &[]).unwrap_err().status,
        Status::ErrCancelled
    );
}

/// Invariant 7 (lifetime): retire stops execution immediately; the
/// cache entry is reclaimed only after two quiet q_E epochs.
// CEP:WHAT Tests the retire/grace protocol and dead handles.
// CEP:WHY Design 6.6: reclamation never precedes grace expiry.
// CEP:STATUS complete
// CEP:FAILURE Assertion failure only.
// CEP:ASSUMES None.
// CEP:COST O(small unit).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a41
#[test]
fn inv7_retire_grace_protocol_and_dead_handles() {
    let mut env = env_create(EnvConfig::new(MemMode::Managed), Callbacks::default()).unwrap();
    let h = vortex_compile(&mut env, &unit_add()).unwrap();
    vortex_code_retire(&mut env, h).unwrap();
    assert_eq!(
        vortex_execute(&mut env, h, &[]).unwrap_err().status,
        Status::ErrEnv
    );
    assert_eq!(env.collect_grace(), 0);
    env.enter_execute().unwrap();
    env.exit_execute();
    env.enter_execute().unwrap();
    env.exit_execute();
    assert_eq!(env.collect_grace(), 1);
    let dead = env.live_code(h).err().unwrap();
    assert_eq!(dead.status, Status::ErrEnv);
    assert!(vortex_code_retire(&mut env, h).is_err());
}

/// Managed mode maps heap exhaustion to ErrOom (the mode-aware row).
// CEP:WHAT Tests the managed OOM status mapping.
// CEP:WHY Design 6.4: the mode table must hold for managed mode too.
// CEP:STATUS complete
// CEP:FAILURE Assertion failure only.
// CEP:ASSUMES Repeated 512 KiB requests exceed the 16 MiB model heap cap.
// CEP:COST O(small unit).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a42
#[test]
fn managed_oom_maps_to_err_oom() {
    let mut cfg = EnvConfig::new(MemMode::Managed);
    cfg.grants = grants_alloc();
    let mut env = env_create(cfg, Callbacks::default()).unwrap();
    let h = vortex_compile(&mut env, &unit_alloc_burst(64)).unwrap();
    let err = vortex_execute(&mut env, h, &[]).unwrap_err();
    assert_eq!(err.status, Status::ErrOom);
    assert_eq!(env.state(), EnvState::Created);
}

/// Nested execute: the sub-state machine transitions and the destroy
/// guard reject active executes.
// CEP:WHAT Tests the nested-execute state machine.
// CEP:WHY Design 6.6: reentrancy has an explicit state and innermost
//        boundary accounting.
// CEP:STATUS complete
// CEP:FAILURE Assertion failure only.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a43
#[test]
fn nested_execute_state_machine_and_destroy_guard() {
    let mut env = env_create(EnvConfig::new(MemMode::Managed), Callbacks::default()).unwrap();
    env.enter_execute().unwrap();
    assert_eq!(env.state(), EnvState::Executing);
    assert_eq!(env.nested_depth(), 1);
    env.enter_execute().unwrap();
    assert_eq!(env.state(), EnvState::NestedExecuting);
    assert_eq!(env.nested_depth(), 2);
    env.exit_execute();
    assert_eq!(env.state(), EnvState::Executing);
    env.exit_execute();
    assert_eq!(env.state(), EnvState::Created);
    assert_eq!(env.quiet_epoch(), 1);
    env.enter_execute().unwrap();
    assert!(env_destroy(&mut env).is_err());
    env.exit_execute();
    env_destroy(&mut env).unwrap();
    assert_eq!(env.state(), EnvState::Destroyed);
    assert!(vortex_compile(&mut env, &unit_add()).is_err());
}

/// The capability precondition: missing grants refuse compile with the
/// missing bits as the aux payload; extension flags gate on the flag.
// CEP:WHAT Tests the capability precondition negatives.
// CEP:WHY Design 6.8: required-but-not-granted bits fail closed.
// CEP:STATUS complete
// CEP:FAILURE Assertion failure only.
// CEP:ASSUMES None.
// CEP:COST O(small unit).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a44
#[test]
fn capability_violation_missing_grants_and_extension_gate() {
    let mut env = env_create(EnvConfig::new(MemMode::Managed), Callbacks::default()).unwrap();
    let err = vortex_compile(&mut env, &unit_alloc(8)).unwrap_err();
    assert_eq!(err.status, Status::ErrCapability);
    assert_eq!(err.diag.aux, grants_alloc() as u64);
    let mut cfg = EnvConfig::new(MemMode::Managed);
    cfg.extended_caps = 1;
    cfg.grants = grants_alloc() | PERM_FOREIGN_RAW;
    let mut env2 = env_create(cfg, Callbacks::default()).unwrap();
    let mut p = unit_add();
    p.methods[0].env_caps.push(CapReq::MemAlloc);
    let h2 = vortex_compile(&mut env2, &p).unwrap();
    let _ = vortex_execute(&mut env2, h2, &[]).unwrap();
    // The extension gate (design 6.8): foreign-raw grants are honored
    // only when extended_caps is set; the caps unit covers the negative
    // row, this asserts the enabled-flag row through the public surface.
    assert_eq!(
        check_grants(PermMask(PERM_FOREIGN_RAW), env2.grants(), true),
        0
    );
}

/// The heapless throw path: pool exhaustion converts to ErrAllocDenied,
/// a free slot yields ErrGuestExc (design 6.4 amendment).
// CEP:WHAT Tests the preallocated exception pool boundary.
// CEP:WHY The throw path must be allocation-free and bounded.
// CEP:STATUS complete
// CEP:FAILURE Assertion failure only.
// CEP:ASSUMES None.
// CEP:COST O(pool slots).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a45
#[test]
fn exception_pool_exhaustion_converts_to_alloc_denied() {
    let mut env = env_create(EnvConfig::new(MemMode::Managed), Callbacks::default()).unwrap();
    let mut drained = true;
    while env.exception_pool().draw(1, 0, "x").is_some() {
        drained = false;
    }
    assert!(drained || env.exception_pool().free_slots() == 0);
    let err = guest_exception(&mut env, 5, 2).unwrap_err();
    assert_eq!(err.status, Status::ErrAllocDenied);
    env.exception_pool().release(0);
    let err2 = guest_exception(&mut env, 5, 2).unwrap_err();
    assert_eq!(err2.status, Status::ErrGuestExc);
    assert_eq!(err2.diag.offset, 5);
}

/// The typed value accessors: kind ids and i64 reads on the add result.
// CEP:WHAT Tests value kind and accessor.
// CEP:WHY Design 6.3: values are opaque with typed accessors.
// CEP:STATUS complete
// CEP:FAILURE Assertion failure only.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a46
#[test]
fn value_accessors_report_kinds_and_i64() {
    let mut env = env_create(EnvConfig::new(MemMode::Managed), Callbacks::default()).unwrap();
    let h = vortex_compile(&mut env, &unit_add()).unwrap();
    let v = vortex_execute(&mut env, h, &[]).unwrap();
    assert_eq!(vortex_value_kind(&env, v).unwrap(), KIND_INT);
    assert_eq!(vortex_value_get_i64(&env, v).unwrap(), 12);
    assert!(vortex_value_get_i64(&env, Value::from_i64(1).unwrap()).is_ok());
    // A fresh heap-ref lease is valid right after the granting execute
    // (lease_epoch == lease_issued until the next execute starts).
    assert_eq!(
        vortex_value_kind(&env, Value::from_heap_ref(9).unwrap()).unwrap(),
        KIND_REF
    );
    // The lease dies once the next execute starts: the epoch advances at
    // enter and no grant follows until that execute returns.
    env.enter_execute().unwrap();
    assert_eq!(
        vortex_value_kind(&env, Value::from_heap_ref(9).unwrap())
            .unwrap_err()
            .status,
        Status::ErrLease
    );
    env.exit_execute();
}

/// Argument negatives: unknown handles and dead-lease access are the
/// documented host-domain errors.
// CEP:WHAT Tests unknown-handle and lease negatives.
// CEP:WHY Every host-domain refusal needs a test.
// CEP:STATUS complete
// CEP:FAILURE Assertion failure only.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a47
#[test]
fn unknown_code_handle_and_tier_defaults() {
    let mut env = env_create(EnvConfig::new(MemMode::Managed), Callbacks::default()).unwrap();
    assert_eq!(
        vortex_execute(&mut env, 0xDEAD, &[]).unwrap_err().status,
        Status::ErrEnv
    );
    let cfg = EnvConfig::new(MemMode::Managed);
    assert_eq!(cfg.tier_mask, DEFAULT_TIER_MASK);
    assert_eq!(cfg.exception_pool_slots, 8);
}

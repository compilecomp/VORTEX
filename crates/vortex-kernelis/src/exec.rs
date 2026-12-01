// CEP:FILE crates/vortex-kernelis/src/exec.rs
// CEP:WHAT The env_create / compile / execute flows: verification, the
//        capability precondition, the heapless gate, the budgeted compile
//        session with quarantine arbitration, T1 planning and install
//        with the T0 fallback, the mode-aware execute backends, and the
//        total fault containment boundary (design 6.2, 6.4, 6.5, 6.7).
// CEP:WHY These three flows are the whole embeddable contract; every
//        invariant (containment, budget, isolation, mode soundness,
//        cancellation) is enforced at exactly one place here.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every failure is a typed Failure per the normative status
//        table; the environment returns to a usable state on each path.
// CEP:ASSUMES Programs pass the UGB verifier before any planning work;
//        panics unwind (panic=abort is a documented build configuration
//        whose contract is process termination).
// CEP:COST Compile O(|B|) plus one budget checkpoint per phase; execute
//        O(guest semantics) plus O(1) boundary and quiescence overhead.
// CEP:EVIDENCE cargo test -p vortex-kernelis
//! The three-call embeddable surface: create, compile, execute.

use crate::allocfx::{self, AllocEffect};
use crate::budget::{Budget, CheckOutcome, Clock};
use crate::caps::{check_grants, required_mask, PermMask};
use crate::config::{Callbacks, EnvConfig, MemMode};
use crate::env::Env;
use crate::status::{failure, map_trap, Diag, Failure, Status};
use std::sync::Arc;
use vortex_nv1::Value;
use vortex_runtime::{Heap, HeapConfig, Trap};
use vortex_t0::{Interp, Outcome};
use vortex_t1::{plan_method, Executor};
use vortex_ugb::{verify, Program};

/// The value kind ids reported by the modeled `vortex_value_kind`.
pub const KIND_INT: u32 = 0;
/// Value kind id for binary64 values.
pub const KIND_F64: u32 = 1;
/// Value kind id for heap references (leased objects).
pub const KIND_REF: u32 = 2;
/// Value kind id for the undefined special immediate.
pub const KIND_UNDEFINED: u32 = 3;

/// Creates an environment from a validated config (design 6.3).
///
/// Thin model of `vortex_env_create`: validation, pool preallocation,
/// grants, and thread affinity are set up before the handle is handed
/// out. Use [`env_create_with_clock`] to inject a deterministic clock.
// CEP:WHAT Creates an environment with the system clock.
// CEP:WHY Goal 1: the first of the three mandatory calls.
// CEP:STATUS complete
// CEP:FAILURE Typed ErrArgs for invalid configs (config validation).
// CEP:ASSUMES None.
// CEP:COST O(pool slots).
// CEP:EVIDENCE cargo test -p vortex-kernelis
pub fn env_create(cfg: EnvConfig, callbacks: Callbacks) -> Result<Env, Failure> {
    env_create_with_clock(cfg, callbacks, None)
}

/// Creates an environment with an injected clock (the deterministic
/// budget-test entry point).
// CEP:WHAT Creates an environment with an explicit clock.
// CEP:WHY Budget behavior (invariant 2) must be testable without wall
//        clock races; the clock is the environment's one time source.
// CEP:STATUS complete
// CEP:FAILURE Typed ErrArgs for invalid configs.
// CEP:ASSUMES The clock is monotonic on one scale.
// CEP:COST O(pool slots).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a21
pub fn env_create_with_clock(
    cfg: EnvConfig,
    callbacks: Callbacks,
    clock: Option<Clock>,
) -> Result<Env, Failure> {
    Env::new(cfg, callbacks, clock)
}

/// Compiles one verified UGB unit into the environment (design 6.3
/// `vortex_compile`): the capability precondition, the heapless static
/// gate, the budgeted session with cancel checks, T1 planning, and the
/// quarantine-or-install arbitration.
///
/// On success returns the opaque code handle whose entry method is
/// index 0. Expired sessions quarantine (no install, ErrTimeout) unless
/// the host opted into install-on-timeout, which installs and reports
/// the modeled spend in the diagnostic aux field.
// CEP:WHAT Runs the full compile flow on one environment.
// CEP:WHY Budget compliance (invariant 2), the capability precondition
//        (design 6.2), and heapless soundness (invariant 4) are checked
//        here, in design order, before any code is installed.
// CEP:STATUS complete
// CEP:FAILURE ErrCapability (missing grants), ErrCompile (verify or
//        heapless gate), ErrCancelled (cancel checkpoint), ErrTimeout
//        (expired session without install-on-timeout).
// CEP:ASSUMES The program is a well-formed unit (verify is run inside).
// CEP:COST O(|B|) plus one checkpoint per phase (design 6.2 complexity).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a22
pub fn vortex_compile(env: &mut Env, program: &Program) -> Result<u32, Failure> {
    env.gate()?;
    let required = required_mask(program, PermMask(0));
    let missing = check_grants(required, env.grants(), env.config().extended_caps != 0);
    if missing != 0 {
        return Err(failure(
            Status::ErrCapability,
            0,
            missing as u64,
            "required capabilities are not granted to this environment",
        ));
    }
    let mut budget = Budget::new(env.config().compile_budget_ns, env.clock());
    env.set_state(crate::env::EnvState::Compiling);
    let outcome = compile_session(env, program, &mut budget);
    env.set_state(crate::env::EnvState::Created);
    outcome
}

/// One compile session under its budget: verify, heapless gate, plan,
/// and the terminal quarantine-or-install arbitration (design 6.7).
// CEP:WHAT Runs the budgeted phases of one compile.
// CEP:WHY The deadline check lives inside the checkpoints; an expired
//        session keeps compiling and is arbitrated once at completion.
// CEP:STATUS complete
// CEP:FAILURE The same typed failures as vortex_compile; no partial
//        install survives a failure (T1 fallback-safety invariant).
// CEP:ASSUMES env.state is Compiling; grants were checked already.
// CEP:COST O(|B|); one clock read per checkpoint.
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a23
fn compile_session(env: &mut Env, program: &Program, budget: &mut Budget) -> Result<u32, Failure> {
    if env.cancelled() {
        return Err(failure(
            Status::ErrCancelled,
            0,
            0,
            "cancel observed at the verification checkpoint",
        ));
    }
    budget.checkpoint(crate::budget::VERIFY_PHASE_NS);
    if let Err(e) = verify(program) {
        return Err(failure(
            Status::ErrCompile,
            0,
            0,
            &format!("unit verification failed: {e:?}"),
        ));
    }
    if budget.session_check(env.cancelled()) == CheckOutcome::Cancelled {
        return Err(failure(
            Status::ErrCancelled,
            0,
            budget.spent_ns(),
            "cancel observed at the scan checkpoint",
        ));
    }
    budget.checkpoint(crate::budget::SCAN_PHASE_NS);
    let effects: Vec<AllocEffect> = program
        .methods
        .iter()
        .map(|m| match m.alloc_effect {
            vortex_ugb::AllocEffect::NoAlloc => AllocEffect::NoAlloc,
            vortex_ugb::AllocEffect::MayAlloc => AllocEffect::MayAlloc,
        })
        .collect();
    let fx = allocfx::scan_unit(program, &effects, 0);
    if env.config().mem_mode == MemMode::Heapless as u32 {
        let runtime_deny_approved = env.config().strict_heapless == 0;
        allocfx::check_heapless(&fx, runtime_deny_approved)?;
    }
    let coverage = vortex_t1::classify(program);
    let mut objects = Vec::new();
    for mi in &coverage.compiled {
        if budget.session_check(env.cancelled()) == CheckOutcome::Cancelled {
            return Err(failure(
                Status::ErrCancelled,
                0,
                budget.spent_ns(),
                "cancel observed at a planning checkpoint",
            ));
        }
        let bytes = program.methods[*mi as usize].code.len() as u64;
        budget.checkpoint(bytes.saturating_mul(crate::budget::MODEL_NS_PER_BYTE));
        match plan_method(program, *mi) {
            Ok(o) => objects.push(o),
            Err(e) => {
                return Err(failure(
                    Status::ErrCompile,
                    0,
                    *mi as u64,
                    &format!("planning failed: {e:?}"),
                ));
            }
        }
    }
    if budget.expired() && env.config().install_on_timeout == 0 {
        return Err(failure(
            Status::ErrTimeout,
            0,
            budget.spent_ns(),
            "compile budget expired; the compilation is quarantined",
        ));
    }
    if budget.expired() {
        let mut d = Diag::new(Status::Ok);
        d.set_message("compile budget expired; installed per install-on-timeout");
        d.aux = budget.spent_ns();
        if let Some(cb) = &env.callbacks().diag {
            cb(&d);
        }
    }
    let mut exe = Executor::new();
    exe.install(objects, program.constants.clone());
    let alloc_sites: Vec<Option<u32>> = fx.methods.iter().map(|m| m.first_alloc_site).collect();
    let handle = env.install_code(
        0,
        Arc::new(program.clone()),
        Arc::new(exe),
        coverage.fallback.len(),
        alloc_sites,
    );
    Ok(handle)
}

/// Everything the execute backend needs, extracted before the boundary
/// so the closure inside catch_unwind owns its data.
struct BackendPlan {
    mode: MemMode,
    arena_cap: u64,
    method: u32,
    on_t1: bool,
    program: Arc<Program>,
    exec: Arc<Executor>,
    alloc_site: Option<u32>,
}

/// Executes a compiled unit (design 6.3 `vortex_execute`).
///
/// The boundary is total: traps map through the normative table with
/// mode-aware allocation rows, panics are contained as ErrInternal, the
/// cancel flag is polled at the entry safepoint, quiescence accounts two
/// boundary operations, and a successful run grants its object leases.
// CEP:WHAT Runs one execute with full fault containment.
// CEP:WHY Invariant 1: every guest outcome maps to exactly one status
//        and the environment stays usable on every path.
// CEP:STATUS complete
// CEP:FAILURE The normative table rows; ErrEnv for unknown/retired
//        handles; ErrLease checks belong to the value accessors.
// CEP:ASSUMES The handle came from vortex_compile on this environment.
// CEP:COST O(guest semantics) plus O(1) boundary overhead.
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a24
pub fn vortex_execute(env: &mut Env, code: u32, args: &[Value]) -> Result<Value, Failure> {
    env.gate()?;
    if env.cancelled() {
        return Err(failure(
            Status::ErrCancelled,
            0,
            0,
            "cancel observed at the execute-entry safepoint",
        ));
    }
    let (method, on_t1, program, exec, alloc_site) = {
        let entry = env.live_code(code)?;
        (
            entry.entry_method,
            entry.fallback_methods == 0,
            Arc::clone(&entry.program),
            Arc::clone(&entry.exec),
            entry
                .alloc_sites
                .get(entry.entry_method as usize)
                .cloned()
                .flatten(),
        )
    };
    let plan = BackendPlan {
        mode: MemMode::from_u32(env.config().mem_mode).unwrap_or(MemMode::Managed),
        arena_cap: env.config().arena_cap_bytes,
        method,
        on_t1,
        program,
        exec,
        alloc_site,
    };
    let owned_args: Vec<Value> = args.to_vec();
    let cbs = env.callbacks().clone();
    env.enter_execute()?;
    let joined = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        execute_backend(&plan, owned_args, &cbs)
    }));
    env.exit_execute();
    let outcome = joined.unwrap_or({
        Err((
            Trap::DeoptStateCorrupt {
                what: "panic contained at the execute root",
            },
            0usize,
        ))
    });
    match outcome {
        Ok((v, _wm)) => {
            env.grant_leases();
            Ok(v)
        }
        Err((t, watermark)) => {
            let (status, offset, aux) =
                map_trap(&t, plan.mode, plan.alloc_site.unwrap_or(0), watermark);
            if status == Status::ErrGuestExc {
                return guest_exception(env, offset, aux);
            }
            Err(failure(status, offset, aux, &fault_text(status)))
        }
    }
}

/// The heapless throw path: draw a preallocated pool record, fill the
/// diagnostic from it, release the record; exhaustion converts to
/// ErrAllocDenied (design 6.4 amendment).
// CEP:WHAT Materializes an uncaught guest exception without allocation.
// CEP:WHY Design 6.4: the throw path draws from the pool; exhaustion is
//        a defined runtime outcome at the boundary.
// CEP:STATUS complete
// CEP:FAILURE ErrGuestExc normally; ErrAllocDenied when the pool is
//        exhausted.
// CEP:ASSUMES aux carries the exception kind id.
// CEP:COST O(message) into the fixed diagnostic buffer.
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a25
pub fn guest_exception(env: &mut Env, offset: u32, aux: u64) -> Result<Value, Failure> {
    let text = format!("uncaught guest exception kind {aux}");
    let drawn = env.exception_pool().draw(aux as u32, offset, &text);
    let Some(_slot) = drawn else {
        return Err(failure(
            Status::ErrAllocDenied,
            offset,
            aux,
            "exception pool exhausted at the throw path",
        ));
    };
    let f = failure(Status::ErrGuestExc, offset, aux, &text);
    env.exception_pool().release(_slot);
    Err(f)
}

/// Diagnostic text for each normative fault row.
// CEP:WHAT Produces the diagnostic message for a mapped status.
// CEP:WHY Design 6.5: diagnostics are written without allocation into a
//        fixed buffer; one text source keeps rows uniform.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(message).
// CEP:EVIDENCE cargo test -p vortex-kernelis
fn fault_text(status: Status) -> String {
    match status {
        Status::ErrTrap => "uncaught bounds or type trap".to_string(),
        Status::ErrCapability => "capability violation".to_string(),
        Status::ErrAllocDenied => "allocation denied at a heapless site".to_string(),
        Status::ErrArenaExhausted => "arena cap exhausted".to_string(),
        Status::ErrOom => "host allocator out of memory".to_string(),
        Status::ErrStackOverflow => "guest call stack exceeded its bound".to_string(),
        Status::ErrInternal => "runtime internal error".to_string(),
        _ => "guest fault".to_string(),
    }
}

/// The mode-aware backend: builds the per-execute heap (empty for
/// heapless, capped for arena, default for managed), dispatches T1 for
/// installed methods, T0 otherwise, and handles deopt and T1
/// stencil-unsupported opcodes transparently by demotion to T0.
///
/// Returns the result value, or the trap plus the heap watermark at the
/// fault (the arena-exhaustion aux payload).
// CEP:WHAT Runs the guest on the mode-correct backend.
// CEP:WHY Mode soundness (invariant 4): heapless denies at the scanned
//        allocating site (the model allocator cannot express a
//        zero-growth heap), arena bounds it by the cap, managed uses
//        the model GC heap; the arena heap is dropped at execute end,
//        the wholesale reset.
// CEP:STATUS complete
// CEP:FAILURE The trap taxonomy; ErrInternal after a repeated deopt; a
//        T1 attempt that hits a stencil-unsupported opcode demotes
//        to the T0 interpreter on a fresh heap.
// CEP:ASSUMES plan.program passed the verifier and the compile gates.
// CEP:COST O(guest semantics).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a26
fn execute_backend(
    plan: &BackendPlan,
    args: Vec<Value>,
    cbs: &Callbacks,
) -> Result<(Value, usize), (Trap, usize)> {
    let heap = match plan.mode {
        MemMode::Heapless => {
            // Runtime deny (design 6.4): an approved heapless unit is
            // refused at its first statically scanned allocating site.
            // The model allocator cannot express a zero-growth heap, so
            // the backend denies before the guest runs; the scanned
            // site offset becomes the diagnostic offset.
            if plan.alloc_site.is_some() {
                return Err((Trap::OutOfMemory, 0));
            }
            HeapConfig {
                initial_regions: 0,
                region_size: crate::config::ARENA_REGION_BYTES,
                max_regions: 0,
            }
        }
        MemMode::Arena => {
            let regions = (plan.arena_cap / crate::config::ARENA_MIN_BYTES).clamp(1, 1024) as usize;
            HeapConfig {
                initial_regions: regions,
                region_size: crate::config::ARENA_REGION_BYTES,
                max_regions: regions,
            }
        }
        MemMode::Managed => HeapConfig::default(),
    };
    if plan.on_t1 && plan.exec.installed(plan.method) {
        let mut hp = Heap::new(heap);
        match plan.exec.run(plan.method, &args, &mut hp) {
            Ok(v) => return Ok((v, hp.arena_size())),
            Err(Trap::Unsupported { .. }) => {
                // The planner admits opcodes the stencil executor does not
                // run (allocation among them): demote to the T0
                // interpreter, which implements the full ISA, on a fresh
                // model heap. Fall through to the T0 path below.
            }
            Err(t) => return Err((t, hp.arena_size())),
        }
    }
    let mut interp = Interp::new((*plan.program).clone());
    interp.heap = Heap::new(heap);
    match interp.run(plan.method, &args) {
        Ok(Outcome::Returned(v)) => Ok((v, interp.heap.arena_size())),
        Ok(Outcome::Deopt(ds)) => {
            let mut d = Diag::new(Status::Ok);
            d.set_message(&format!("deopt-driven demotion: {}", ds.reason));
            if let Some(cb) = &cbs.diag {
                cb(&d);
            }
            let mut retry = Interp::new((*plan.program).clone());
            retry.heap = Heap::new(heap);
            match retry.run(plan.method, &args) {
                Ok(Outcome::Returned(v)) => Ok((v, retry.heap.arena_size())),
                Ok(Outcome::Deopt(_)) => Err((
                    Trap::DeoptStateCorrupt {
                        what: "deopt repeated after demotion",
                    },
                    retry.heap.arena_size(),
                )),
                Err(t) => Err((t, retry.heap.arena_size())),
            }
        }
        Err(t) => Err((t, interp.heap.arena_size())),
    }
}

/// The modeled `vortex_value_kind`: lease check, then the NV-1 category.
// CEP:WHAT Classifies a value with the lease contract applied.
// CEP:WHY Design 6.3: value kinds are the opaque-value surface; dead
//        leases are a defined access failure, not a dangling read.
// CEP:STATUS complete
// CEP:FAILURE ErrLease for dead unpinned object leases.
// CEP:ASSUMES None.
// CEP:COST O(|pins|) for references, O(1) otherwise.
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a27
pub fn vortex_value_kind(env: &Env, v: Value) -> Result<u32, Failure> {
    env.check_lease(v)?;
    Ok(match Value::classify_word(v.bits()) {
        vortex_nv1::Classification::Int(_) => KIND_INT,
        vortex_nv1::Classification::FloatBits(_) => KIND_F64,
        vortex_nv1::Classification::HeapRef(_) => KIND_REF,
        vortex_nv1::Classification::Special(_) => KIND_UNDEFINED,
        vortex_nv1::Classification::Invalid => {
            return Err(failure(
                Status::ErrArgs,
                0,
                v.bits(),
                "value carries the reserved-invalid word",
            ))
        }
    })
}

/// The modeled `vortex_value_get_i64` accessor.
// CEP:WHAT Reads an i64 out of a value.
// CEP:WHY Typed accessors are the ABI-stable read surface (design 6.3).
// CEP:STATUS complete
// CEP:FAILURE ErrLease for dead leases; ErrArgs for non-integer values.
// CEP:ASSUMES None.
// CEP:COST O(|pins|) for references, O(1) otherwise.
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a28
pub fn vortex_value_get_i64(env: &Env, v: Value) -> Result<i64, Failure> {
    env.check_lease(v)?;
    v.as_i64().ok_or_else(|| {
        failure(
            Status::ErrArgs,
            0,
            v.bits(),
            "value is not an integer immediate",
        )
    })
}

/// The modeled `vortex_value_pin`: extends a lease past the next
/// execute; returns the pin handle.
// CEP:WHAT Pins an object lease.
// CEP:WHY Design 6.3: hosts holding results across executes must pin;
//        pinned values are copied out under the pin contract.
// CEP:STATUS complete
// CEP:FAILURE ErrLease (dead lease), ErrArgs (non-reference value).
// CEP:ASSUMES None.
// CEP:COST O(|pins|).
// CEP:EVIDENCE cargo test -p vortex-kernelis
pub fn vortex_value_pin(env: &mut Env, v: Value) -> Result<u32, Failure> {
    env.pin_value(v)
}

/// The modeled `vortex_code_retire`: enqueue retirement; reclamation
/// happens at grace expiry (design 6.6).
// CEP:WHAT Retires a code handle.
// CEP:WHY Ownership-based lifetime: no eager free under live frames.
// CEP:STATUS complete
// CEP:FAILURE ErrEnv for unknown handles or destroyed environments.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-kernelis
pub fn vortex_code_retire(env: &mut Env, code: u32) -> Result<(), Failure> {
    env.code_retire(code)
}

/// The modeled `vortex_env_destroy`: joins the grace protocol, then
/// marks the environment destroyed.
// CEP:WHAT Destroys an environment.
// CEP:WHY Invariant 7: destroy waits for grace expiry on resident code.
// CEP:STATUS complete
// CEP:FAILURE ErrEnv while executes are active.
// CEP:ASSUMES None.
// CEP:COST O(|codes|).
// CEP:EVIDENCE cargo test -p vortex-kernelis
pub fn env_destroy(env: &mut Env) -> Result<(), Failure> {
    env.destroy()
}

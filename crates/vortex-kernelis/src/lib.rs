// CEP:FILE crates/vortex-kernelis/src/lib.rs
// CEP:WHAT Embeddable JIT Interface: the env_create / compile / execute
//        surface with bounded compile budgets, heapless/arena/managed
//        memory modes, per-environment capability grants, total fault
//        containment, and ownership-based code lifetime (design 6.x,
//        this set).
// CEP:WHY Part IV subsystem: hosts embed the engine behind three calls
//        with bounded latency, no pause surprises, and no fault leakage.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every failure is a typed Failure carrying one normative
//        status (status.rs table) and a structured diagnostic; the
//        environment stays usable after every contained fault.
// CEP:ASSUMES Programs are UGB units; panics unwind (panic=abort is a
//        documented build configuration whose contract is process
//        termination); the C ABI is modeled with safe Rust types because
//        the crate forbids unsafe code.
// CEP:COST Compile O(|B|) under the budget contract (quantum capped at
//        one tenth of the budget); execute O(guest semantics) plus O(1)
//        boundary and quiescence overhead; arena reset is the drop of a
//        per-execute heap.
// CEP:EVIDENCE cargo test -p vortex-kernelis
//! VORTEX kernelis: the embeddable JIT interface subsystem.
//!
//! Modules:
//! - [`status`] normative status table, diagnostics, the total trap
//!   mapping (design 6.5).
//! - [`config`] environment configuration, memory modes, tier mask,
//!   size-first validation (design 6.3, 6.4).
//! - [`caps`] the per-environment capability surface and the owned
//!   32-bit token-format extension (design 6.8).
//! - [`allocfx`] the allocation-effect bit scan and the heapless
//!   soundness check (design 6.4).
//! - [`budget`] deadline checkpoints, the capped quantum, and the
//!   quarantine / install-on-timeout arbitration (design 6.7).
//! - [`env`] the environment host object: state machine, handles,
//!   exception pool, quiescence, code cache (design 6.3, 6.6).
//! - [`exec`] the create / compile / execute flows with the containment
//!   boundary (design 6.2, 6.5, 6.7).

#![forbid(unsafe_code)]
#![warn(missing_docs)]
// The typed Failure carries the fixed 96-byte diagnostic buffer of the
// ABI by value (design 6.5: diagnostics are written without allocation
// into a fixed buffer), so every Result here returns an intentionally
// large Err variant.
#![allow(clippy::result_large_err)]

pub mod allocfx;
pub mod budget;
pub mod caps;
pub mod config;
pub mod env;
pub mod envpool;
pub mod exec;
pub mod status;

pub use allocfx::{check_heapless, scan_unit, AllocEffect, MethodFx, UnitFx};
pub use budget::{quantum_ns, Budget, CheckOutcome, Clock, MODEL_NS_PER_BYTE};
pub use caps::{
    check_grants, pack_token, perm_bit, required_mask, unpack_token, PermMask, EXTENDED_FLAGS,
    PERM_FOREIGN_EXPOSE, PERM_FOREIGN_RAW, PERM_FOREIGN_ROOT, PERM_POLYGLOT_EXPORT,
};
pub use config::{
    Callbacks, EnvConfig, MemMode, ARENA_MIN_BYTES, DEFAULT_COMPILE_BUDGET_NS, DEFAULT_TIER_MASK,
};
pub use env::{CodeEntry, Env, EnvState, ExceptionPool, HandlePayload, HandleTable};
pub use exec::{
    env_create, env_create_with_clock, env_destroy, guest_exception, vortex_code_retire,
    vortex_compile, vortex_execute, vortex_value_get_i64, vortex_value_kind, vortex_value_pin,
    KIND_F64, KIND_INT, KIND_REF, KIND_UNDEFINED,
};
pub use status::{
    failure, map_trap, Diag, Failure, Status, STATUS_ERR_ALLOC_DENIED, STATUS_ERR_ARENA_EXHAUSTED,
    STATUS_ERR_ARGS, STATUS_ERR_CANCELLED, STATUS_ERR_CAPABILITY, STATUS_ERR_COMPILE,
    STATUS_ERR_ENV, STATUS_ERR_GUEST_EXC, STATUS_ERR_INTERNAL, STATUS_ERR_LEASE, STATUS_ERR_OOM,
    STATUS_ERR_STACK_OVERFLOW, STATUS_ERR_TIMEOUT, STATUS_ERR_TRAP, STATUS_OK,
};

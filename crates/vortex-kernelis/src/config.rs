// CEP:FILE crates/vortex-kernelis/src/config.rs
// CEP:WHAT Environment configuration: memory modes, tier mask, budgets,
//        and the size-first validation contract (design 6.3, 6.4, 6.7).
// CEP:WHY ABI stability (invariant 5) starts at config validation; one
//        total validator keeps handle creation from inventing defaults.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE validate returns typed argument errors.
// CEP:ASSUMES Size-first ABI: abi_size must equal size_of::<EnvConfig>.
// CEP:COST O(1) validation.
// CEP:EVIDENCE cargo test -p vortex-kernelis
//! Environment configuration and memory modes.

use crate::status::{failure, Diag, Failure, Status};
use std::sync::Arc;

/// Memory modes (design 6.4 table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum MemMode {
    /// Guest allocation rejected at compile time; runtime deny for
    /// approved dynamic sites; no pauses by construction.
    Heapless = 0,
    /// Per-execute arena with a hard cap; wholesale reset at the next
    /// execute; no pauses by construction.
    Arena = 1,
    /// Full GC embedding (GC pauses documented by the GC subsystem).
    Managed = 2,
}

impl MemMode {
    /// Decodes the numeric mode; `None` outside the defined set.
    // CEP:WHAT Decodes a memory mode value.
    // CEP:WHY Config values from hosts are untrusted; decode is total.
    // CEP:STATUS complete
    // CEP:FAILURE None for undefined modes.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn from_u32(v: u32) -> Option<MemMode> {
        match v {
            0 => Some(MemMode::Heapless),
            1 => Some(MemMode::Arena),
            2 => Some(MemMode::Managed),
            _ => None,
        }
    }
}

/// Tier mask bits: which tiers an environment may run (design 6.2).
pub const TIER_T0: u32 = 1;
/// Tier mask bit for the T1 baseline tier.
pub const TIER_T1: u32 = 2;
/// Tier mask bit for the T2 tier.
pub const TIER_T2: u32 = 4;
/// Tier mask bit for T3 (declared, unavailable in this build).
pub const TIER_T3: u32 = 8;
/// Tier mask bit for T4 (declared, unavailable in this build).
pub const TIER_T4: u32 = 16;
/// Default pipeline mask: T1+T2 optimization with the T0 interpreter as
/// the defined fallback backend (design 6.1, goal 2).
pub const DEFAULT_TIER_MASK: u32 = TIER_T0 | TIER_T1 | TIER_T2;
/// Default compile budget: 1 ms wall clock (design 6.3).
pub const DEFAULT_COMPILE_BUDGET_NS: u64 = 1_000_000;
/// Smallest valid arena cap: one 4 KiB region.
pub const ARENA_MIN_BYTES: u64 = 4096;
/// Arena region granularity.
pub const ARENA_REGION_BYTES: usize = 4096;
/// Default preallocated exception-pool slots (design 6.4).
pub const DEFAULT_POOL_SLOTS: u32 = 8;

/// Environment configuration (design 6.3 `vortex_env_cfg`, size-first).
///
/// Host callbacks live in `Callbacks` (Rust-side substitute for the C
/// function-pointer fields; see the crate notes on the ABI substitution).
#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct EnvConfig {
    /// Must equal `size_of::<EnvConfig>()` (ABI stability: size first).
    pub abi_size: u32,
    /// Which of T0..T4 may run; T3/T4 bits are rejected in this build.
    pub tier_mask: u32,
    /// Memory mode (numeric `MemMode`).
    pub mem_mode: u32,
    /// Wall-clock compile budget in nanoseconds (default 1,000,000).
    pub compile_budget_ns: u64,
    /// Arena cap in bytes for arena mode (min 4096, 4 KiB granularity).
    pub arena_cap_bytes: u64,
    /// Preallocated exception-pool slots (heapless throw path).
    pub exception_pool_slots: u32,
    /// Strict heapless: reject any allocating or dynamic site at compile
    /// time (0 = reject, nonzero = reject).
    pub strict_heapless: u32,
    /// Install-on-timeout opt-in: expired compilations install anyway
    /// (handle is reported in the diagnostic aux field) instead of being
    /// quarantined (design 6.7).
    pub install_on_timeout: u32,
    /// Capability-format extension enable: 32-bit permission mask with
    /// the foreign/polyglot flags (design 6.8).
    pub extended_caps: u32,
    /// Granted permission bits (low half: UGB permission ordinals;
    /// high half: the extension flags when `extended_caps` is on).
    pub grants: u32,
    /// Create the environment thread-shared instead of thread-affine
    /// (equivalent of `vortex_env_make_shared` at create time).
    pub thread_shared: u32,
}

impl EnvConfig {
    /// A validated-by-default configuration for a memory mode.
    // CEP:WHAT Builds a default configuration for one memory mode.
    // CEP:WHY Goal 1 (three-call integration): defaults must be sane.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; run validate after field overrides.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn new(mode: MemMode) -> EnvConfig {
        EnvConfig {
            abi_size: core::mem::size_of::<EnvConfig>() as u32,
            tier_mask: DEFAULT_TIER_MASK,
            mem_mode: mode as u32,
            compile_budget_ns: DEFAULT_COMPILE_BUDGET_NS,
            arena_cap_bytes: 64 * ARENA_MIN_BYTES,
            exception_pool_slots: DEFAULT_POOL_SLOTS,
            strict_heapless: 1,
            install_on_timeout: 0,
            extended_caps: 0,
            grants: 0,
            thread_shared: 0,
        }
    }

    /// Total config validation; violations map to `VORTEX_ERR_ARGS`.
    // CEP:WHAT Validates size-first ABI, modes, budgets, and tier bits.
    // CEP:WHY Invariant 5 starts here; a mis-sized struct must never be
    //        interpreted field-wise (classic C ABI failure mode).
    // CEP:STATUS complete
    // CEP:FAILURE Typed ErrArgs for every invalid field value.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    // CEP:ID: KERNELIS-a02
    pub fn validate(&self) -> Result<(), Failure> {
        if self.abi_size != core::mem::size_of::<EnvConfig>() as u32 {
            return Err(failure(
                Status::ErrArgs,
                0,
                self.abi_size as u64,
                "abi_size does not match the EnvConfig layout",
            ));
        }
        if MemMode::from_u32(self.mem_mode).is_none() {
            return Err(failure(
                Status::ErrArgs,
                0,
                self.mem_mode as u64,
                "unknown mem_mode",
            ));
        }
        if self.compile_budget_ns == 0 {
            return Err(failure(
                Status::ErrArgs,
                0,
                0,
                "compile_budget_ns must be nonzero (the budget knob is the contract)",
            ));
        }
        if self.tier_mask == 0 {
            return Err(failure(
                Status::ErrArgs,
                0,
                0,
                "tier_mask must select at least one tier",
            ));
        }
        if self.tier_mask & (TIER_T3 | TIER_T4) != 0 {
            return Err(failure(
                Status::ErrArgs,
                0,
                (self.tier_mask & (TIER_T3 | TIER_T4)) as u64,
                "T3/T4 are declared but have no backend in this build",
            ));
        }
        if self.mem_mode == MemMode::Arena as u32 && self.arena_cap_bytes < ARENA_MIN_BYTES {
            return Err(failure(
                Status::ErrArgs,
                0,
                self.arena_cap_bytes,
                "arena_cap_bytes below the 4096-byte region granularity",
            ));
        }
        if self.exception_pool_slots == 0 {
            return Err(failure(
                Status::ErrArgs,
                0,
                0,
                "exception_pool_slots must be at least 1",
            ));
        }
        Ok(())
    }
}

/// The diagnostics sink: invoked once per modeled diagnostic event.
pub type DiagSink = Arc<dyn Fn(&Diag) + Send + Sync>;

/// The cancel poll: invoked at checkpoints and safepoints.
pub type CancelSink = Arc<dyn Fn() -> bool + Send + Sync>;

/// Host-provided callbacks (design 6.3 `vortex_alloc_cb`/`diag`/`cancel`).
///
/// The C ABI passes raw context pointers; this safe model uses shared
/// closures instead (documented ABI substitution; `forbid(unsafe_code)`
/// rules out raw-pointer context plumbing).
#[derive(Clone, Default)]
pub struct Callbacks {
    /// Optional diagnostics sink (deopt events, guest exceptions).
    pub diag: Option<DiagSink>,
    /// Optional cancel flag source, polled at checkpoints/safepoints.
    pub cancel: Option<CancelSink>,
}

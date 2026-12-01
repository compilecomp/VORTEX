// CEP:FILE crates/vortex-kernelis/src/env.rs
// CEP:WHAT The Kernelis environment host object: validated configuration,
//        capability grants, thread affinity, the quiescent-state counter,
//        the preallocated exception pool, the code cache with the
//        retire/grace protocol, and the opaque u32 handle registry.
// CEP:WHY Invariant 3 (environment isolation) and invariant 7 (lifetime
//        safety) live in exactly one owned state object; the C ABI layer
//        and the execute flow operate on it without duplicating policy.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE State and gate violations return typed ErrEnv/ErrArgs
//        failures; the object never panics on bad handles.
// CEP:ASSUMES One environment per value; thread sharing is explicit via
//        the config flag; no raw pointers are stored (forbid(unsafe)).
// CEP:COST O(1) per handle, lease, pool, and boundary operation;
//        O(|retired|) per grace collection.
// CEP:EVIDENCE cargo test -p vortex-kernelis
//! The Kernelis environment: state machine, handles, pool, quiescence.
//!
//! The environment owns every piece of mutable per-embedding state: the
//! validated configuration (design 6.3), the capability grants (design
//! 6.8), thread affinity or the shared flag (design 6.6), the quiescent
//! state counter q_E that drives the code retirement grace protocol
//! (design 6.6), the preallocated exception pool of the heapless throw
//! path (design 6.4), the code cache whose entries are reclaimed only
//! after grace expiry, and a registry of opaque `u32` handles. The
//! registry stores no raw pointers: code entries carry `Arc` shared
//! ownership, pins carry the leased heap offset.

use crate::budget::Clock;
use crate::config::EnvConfig;
use crate::status::{failure, Failure, Status};
use std::sync::Arc;
use vortex_t1::Executor;
use vortex_ugb::Program;

/// Environment state machine (design 6.7):
/// `created -> compiling <=> executing -> destroyed` with the
/// nested-executing state for reentrancy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvState {
    /// Freshly created or between calls; usable.
    Created,
    /// A compile session is in progress on this environment.
    Compiling,
    /// One execute is active on this thread.
    Executing,
    /// A guest callback re-entered execute; the innermost active run
    /// owns cancel polling and the sub-arena.
    NestedExecuting,
    /// Destroyed after grace expiry; every entry rejects from here.
    Destroyed,
}

/// Payload behind an opaque handle id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandlePayload {
    /// A compiled unit: the entry method index of the installed code.
    Code(u32),
    /// A pinned object lease: the heap-relative offset copied out.
    Pin(u64),
}

/// One registry slot: generation counter plus payload.
struct HandleSlot {
    gen: u32,
    live: bool,
    payload: Option<HandlePayload>,
}

/// The opaque `u32` handle registry (design 6.3: all handles opaque).
///
/// Ids pack a generation counter and a slot index so a stale id handed
/// back after reclamation decodes to a different generation and misses
/// instead of aliasing a live handle. No raw pointers are stored.
#[derive(Default)]
pub struct HandleTable {
    slots: Vec<HandleSlot>,
    free: Vec<u32>,
}

impl HandleTable {
    /// Allocates a handle for `payload`; returns the opaque id.
    // CEP:WHAT Allocates an opaque handle id for a payload.
    // CEP:WHY All ABI handles flow through one registry so lifetime
    //        checks (unknown, retired, stale) are uniform.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; the free list grows the slot vector.
    // CEP:ASSUMES Ids are u32: generation in the high 16 bits, slot in
    //        the low 16; both are far beyond model sizes.
    // CEP:COST O(1) amortized.
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    // CEP:ID: KERNELIS-a09
    pub fn alloc(&mut self, payload: HandlePayload) -> u32 {
        let idx = match self.free.pop() {
            Some(i) => i as usize,
            None => {
                self.slots.push(HandleSlot {
                    gen: 0,
                    live: false,
                    payload: None,
                });
                self.slots.len() - 1
            }
        };
        let slot = &mut self.slots[idx];
        slot.gen = slot.gen.wrapping_add(1);
        slot.live = true;
        slot.payload = Some(payload);
        ((slot.gen as u32) << 16) | idx as u32
    }

    /// Looks a handle up; `None` for unknown, stale, or retired ids.
    // CEP:WHAT Resolves an opaque id to its payload.
    // CEP:WHY Every entry-point handle check goes through one lookup so
    //        stale ids cannot alias live slots.
    // CEP:STATUS complete
    // CEP:FAILURE None for any non-live or generation-mismatched id.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn lookup(&self, id: u32) -> Option<HandlePayload> {
        let idx = (id & 0xFFFF) as usize;
        let slot = self.slots.get(idx)?;
        if !slot.live || (id >> 16) != slot.gen {
            return None;
        }
        slot.payload
    }

    /// Retires a handle: the slot stops resolving and its generation
    /// stays pinned so the old id stays dead until reallocation.
    // CEP:WHAT Retires a handle id.
    // CEP:WHY Code retirement (design 6.6) and pin release must make an
    //        id unusable without eagerly freeing the payload.
    // CEP:STATUS complete
    // CEP:FAILURE None for unknown ids (idempotent).
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    // CEP:ID: KERNELIS-a10
    pub fn retire(&mut self, id: u32) -> Option<HandlePayload> {
        let idx = (id & 0xFFFF) as usize;
        let slot = self.slots.get_mut(idx)?;
        if !slot.live || (id >> 16) != slot.gen {
            return None;
        }
        slot.live = false;
        self.free.push(idx as u32);
        slot.payload.take()
    }
}

/// One preallocated exception-pool record (design 6.4 amendment).
#[derive(Debug, Clone, Copy)]
pub struct ExceptionRecord {
    /// Guest exception kind id.
    pub kind: u32,
    /// UGB offset of the throw site.
    pub offset: u32,
    /// Message bytes (truncated at the record size).
    pub message: [u8; 96],
    /// Valid message length.
    pub message_len: u32,
}

/// The preallocated exception pool: slots drawn without allocation on
/// the throw path; exhaustion is a defined runtime outcome.
#[derive(Debug)]
pub struct ExceptionPool {
    slots: Vec<Option<ExceptionRecord>>,
    free: Vec<u32>,
}

impl ExceptionPool {
    /// Preallocates `slots` free records at creation time.
    // CEP:WHAT Builds the pool with its full complement of free slots.
    // CEP:WHY Design 6.4: the throw path must be allocation-free, so the
    //        pool is built once at env creation.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES slots >= 1 (enforced by config validation).
    // CEP:COST O(slots).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn new(slots: u32) -> ExceptionPool {
        ExceptionPool {
            slots: vec![None; slots as usize],
            free: (0..slots).rev().collect(),
        }
    }

    /// Draws one record slot; `None` when the pool is exhausted.
    // CEP:WHAT Draws a preallocated exception record.
    // CEP:WHY The boundary fills the record without allocation; pool
    //        exhaustion converts to ErrAllocDenied by design 6.4.
    // CEP:STATUS complete
    // CEP:FAILURE None when exhausted (the caller maps the outcome).
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    // CEP:ID: KERNELIS-a11
    pub fn draw(&mut self, kind: u32, offset: u32, msg: &str) -> Option<u32> {
        let idx = self.free.pop()?;
        let bytes = msg.as_bytes();
        let n = bytes.len().min(96);
        let mut rec = ExceptionRecord {
            kind,
            offset,
            message: [0; 96],
            message_len: n as u32,
        };
        rec.message[..n].copy_from_slice(&bytes[..n]);
        self.slots[idx as usize] = Some(rec);
        Some(idx)
    }

    /// Returns a drawn slot to the free list.
    // CEP:WHAT Releases a drawn exception record.
    // CEP:WHY Caught exceptions must recycle their records or the pool
    //        would drain under repeated caught throws.
    // CEP:STATUS complete
    // CEP:FAILURE Unknown slots are ignored (idempotent).
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn release(&mut self, slot: u32) {
        let idx = slot as usize;
        if idx < self.slots.len() && self.slots[idx].is_some() {
            self.slots[idx] = None;
            self.free.push(slot);
        }
    }

    /// Number of free slots remaining.
    // CEP:WHAT Reports free-pool capacity.
    // CEP:WHY Tests and diagnostics read the watermark of the pool.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn free_slots(&self) -> u32 {
        self.free.len() as u32
    }
}

/// One installed compiled unit in the code cache.
pub struct CodeEntry {
    /// Opaque handle id of this code object.
    pub handle: u32,
    /// Entry method index the unit was compiled for.
    pub entry_method: u32,
    /// The verified program backing both T1 and the T0 fallback.
    pub program: Arc<Program>,
    /// Installed T1 code (empty for units whose methods all fell back).
    pub exec: Arc<Executor>,
    /// Number of methods that must execute on T0 (fallback coverage).
    pub fallback_methods: usize,
    /// Statically known first allocating site per method (0 when none);
    /// the heapless runtime-deny diagnostic uses it.
    pub alloc_sites: Vec<u32>,
    /// Retirement state: `Some(epoch)` once retired at that q_E epoch.
    pub retired_at: Option<u64>,
}

/// A retirement queued for grace collection.
#[derive(Debug, Clone, Copy)]
struct RetireRecord {
    /// Index into the code cache.
    entry: usize,
    /// q_E epoch at retirement.
    epoch: u64,
}

/// The environment host object (design 6.3 `vortex_env*`).
///
/// All mutation is `&mut self`: the safe-model substitute for the C
/// opaque-handle discipline is exclusive borrowing, which also enforces
/// thread affinity structurally for non-shared environments.
pub struct Env {
    cfg: EnvConfig,
    grants: crate::caps::PermMask,
    affinity: Option<std::thread::ThreadId>,
    state: EnvState,
    nested_depth: u32,
    active_executes: u32,
    quiet_epoch: u64,
    handles: HandleTable,
    codes: Vec<CodeEntry>,
    pool: ExceptionPool,
    /// Epoch of the execute that issued the currently live leases.
    lease_issued: u64,
    /// Bumped at every execute entry; prior unpinned leases die.
    lease_epoch: u64,
    /// Heap offsets pinned past the next execute (copied out).
    pins: Vec<u64>,
    retired: Vec<RetireRecord>,
    /// Count of code entries reclaimed after grace expiry.
    pub reclaimed: u64,
    callbacks: crate::config::Callbacks,
    clock: Clock,
}

impl Env {
    /// Builds an environment from a validated config (design 6.3
    /// `vortex_env_create`); callers must run `EnvConfig::validate` first.
    // CEP:WHAT Constructs the environment: pool, grants, affinity, clock.
    // CEP:WHY Goal 1: create is the only mandatory setup call and must
    //        preallocate every pool the error path needs.
    // CEP:STATUS complete
    // CEP:FAILURE Typed ErrArgs when the config fails validation.
    // CEP:ASSUMES Callbacks and clock are host-supplied; the default
    //        clock is the monotonic system clock.
    // CEP:COST O(pool slots) plus O(1) bookkeeping.
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    // CEP:ID: KERNELIS-a12
    pub fn new(
        cfg: EnvConfig,
        callbacks: crate::config::Callbacks,
        clock: Option<Clock>,
    ) -> Result<Env, Failure> {
        cfg.validate()?;
        let slots = cfg.exception_pool_slots.max(1);
        Ok(Env {
            grants: crate::caps::PermMask(cfg.grants),
            affinity: if cfg.thread_shared != 0 {
                None
            } else {
                Some(std::thread::current().id())
            },
            cfg,
            state: EnvState::Created,
            nested_depth: 0,
            active_executes: 0,
            quiet_epoch: 0,
            handles: HandleTable::default(),
            codes: Vec::new(),
            pool: ExceptionPool::new(slots),
            lease_issued: 0,
            lease_epoch: 0,
            pins: Vec::new(),
            retired: Vec::new(),
            reclaimed: 0,
            callbacks,
            clock: clock.unwrap_or_else(crate::budget::system_clock),
        })
    }

    /// The validated configuration the environment was created with.
    // CEP:WHAT Reads the environment configuration back.
    // CEP:WHY The execute flow dispatches on mode and tier bits.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn config(&self) -> &EnvConfig {
        &self.cfg
    }

    /// The capability grants of this environment (design 6.8).
    // CEP:WHAT Reads the granted permission mask.
    // CEP:WHY The compile flow checks requirements against these grants.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn grants(&self) -> crate::caps::PermMask {
        self.grants
    }

    /// The host clock the environment was created with.
    // CEP:WHAT Reads the environment clock.
    // CEP:WHY Budget sessions open against one clock per environment.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn clock(&self) -> Clock {
        Arc::clone(&self.clock)
    }

    /// The diagnostics and cancel callbacks of this environment.
    // CEP:WHAT Reads the host callbacks.
    // CEP:WHY The boundary emits diagnostics and polls cancel here.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn callbacks(&self) -> &crate::config::Callbacks {
        &self.callbacks
    }

    /// Polls the host cancel callback (`false` when none is installed).
    // CEP:WHAT Polls the cancel flag source.
    // CEP:WHY Invariant 6: checkpoints poll one flag source.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(callback).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn cancelled(&self) -> bool {
        self.callbacks
            .cancel
            .as_ref()
            .map(|f| f())
            .unwrap_or(false)
    }

    /// Transitions the state machine (compile and execute flows).
    // CEP:WHAT Sets the state machine state.
    // CEP:WHY The state machine of design 6.7 has explicit states.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Crate-internal transition discipline.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub(crate) fn set_state(&mut self, s: EnvState) {
        self.state = s;
    }

    /// Grants the leases of the current execute generation: object
    /// results of this run stay valid until the next execute.
    // CEP:WHAT Marks the current epoch as the lease grant epoch.
    // CEP:WHY Design 6.3: leases are granted at execute return, so a
    //        later execute start kills the earlier grant (invariant 4).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Called once per successful execute.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn grant_leases(&mut self) {
        self.lease_issued = self.lease_epoch;
    }

    /// The current environment state.
    // CEP:WHAT Reports the state machine state.
    // CEP:WHY The debug-mode validator (design 6.7) stamps every entry.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn state(&self) -> EnvState {
        self.state
    }

    /// Current nested-execute depth (0 = outermost).
    // CEP:WHAT Reports the nested-execute depth.
    // CEP:WHY Design 6.6: the pending-slot stack and innermost-cancel
    //        contract are keyed on this depth.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn nested_depth(&self) -> u32 {
        self.nested_depth
    }

    /// The quiescent-state counter q_E (design 6.6).
    // CEP:WHAT Reads the quiet epoch counter.
    // CEP:WHY Grace expiry is measured in quiet epochs; tests assert on
    //        the counter directly.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn quiet_epoch(&self) -> u64 {
        self.quiet_epoch
    }

    /// The thread-affinity and state gate every public entry consults.
    ///
    /// Rejects destroyed environments, cross-thread calls on affine
    /// environments, and (for `require_quiet`) state conflicts.
    // CEP:WHAT Gates an entry point on affinity, state, and liveness.
    // CEP:WHY Design 6.6: cross-thread calls on affine environments
    //        return ErrEnv; destroyed environments reject everything.
    // CEP:STATUS complete
    // CEP:FAILURE Typed ErrEnv on every rejection path.
    // CEP:ASSUMES Called at the top of every public flow.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    // CEP:ID: KERNELIS-a13
    pub fn gate(&self) -> Result<(), Failure> {
        if self.state == EnvState::Destroyed {
            return Err(failure(
                Status::ErrEnv,
                0,
                0,
                "environment is destroyed",
            ));
        }
        if let Some(id) = self.affinity {
            if std::thread::current().id() != id {
                return Err(failure(
                    Status::ErrEnv,
                    0,
                    0,
                    "environment is thread-affine; use thread_shared",
                ));
            }
        }
        Ok(())
    }

    /// Execute-boundary enter: quiescence accounting plus the state
    /// transition to executing or nested-executing (design 6.6, 6.7).
    // CEP:WHAT Enters the execute boundary.
    // CEP:WHY Invariant 7: q_E advances only when no execute is active,
    //        which is what makes retired code safe under live frames.
    // CEP:STATUS complete
    // CEP:FAILURE ErrEnv when the environment is destroyed or the state
    //        machine is mid-compile.
    // CEP:ASSUMES Paired with exit_execute on every path.
    // CEP:COST O(1): the modeled two counter ops per boundary.
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    // CEP:ID: KERNELIS-a14
    pub fn enter_execute(&mut self) -> Result<(), Failure> {
        self.gate()?;
        if self.state == EnvState::Compiling {
            return Err(failure(
                Status::ErrEnv,
                0,
                0,
                "environment is compiling; execute is not reentrant into compile",
            ));
        }
        if self.active_executes == 0 {
            self.lease_epoch = self.lease_epoch.wrapping_add(1);
        }
        self.active_executes += 1;
        self.nested_depth += 1;
        self.state = if self.nested_depth > 1 {
            EnvState::NestedExecuting
        } else {
            EnvState::Executing
        };
        Ok(())
    }

    /// Execute-boundary exit: reverses enter; q_E advances when the last
    /// active execute leaves (the modeled two atomic ops per boundary).
    // CEP:WHAT Exits the execute boundary.
    // CEP:WHY Every path (fault or success) must exit exactly once so
    //        the state machine returns to a usable state (invariant 1).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; unmatched exits saturate at zero.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    // CEP:ID: KERNELIS-a15
    pub fn exit_execute(&mut self) {
        self.active_executes = self.active_executes.saturating_sub(1);
        self.nested_depth = self.nested_depth.saturating_sub(1);
        if self.active_executes == 0 {
            self.quiet_epoch = self.quiet_epoch.wrapping_add(1);
            if self.nested_depth == 0 {
                self.state = EnvState::Created;
            }
        } else if self.nested_depth > 0 {
            self.state = if self.nested_depth > 1 {
                EnvState::NestedExecuting
            } else {
                EnvState::Executing
            };
        }
    }

    /// Enqueues retirement of one code handle (design 6.6
    /// `vortex_code_retire`): the handle stops resolving immediately and
    /// the cache entry is reclaimed at grace expiry.
    // CEP:WHAT Retires a code handle into the grace queue.
    // CEP:WHY Invariant 7: reclamation never precedes grace expiry, so
    //        frames still inside the code stay safe.
    // CEP:STATUS complete
    // CEP:FAILURE ErrEnv for unknown handles or destroyed environments.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    // CEP:ID: KERNELIS-a16
    pub fn code_retire(&mut self, handle: u32) -> Result<(), Failure> {
        self.gate()?;
        match self.handles.lookup(handle) {
            Some(HandlePayload::Code(_)) => {}
            _ => {
                return Err(failure(Status::ErrEnv, 0, handle as u64, "unknown code handle"));
            }
        }
        self.handles.retire(handle);
        let entry_idx = self.codes.iter().position(|c| c.handle == handle);
        if let Some(i) = entry_idx {
            self.codes[i].retired_at = Some(self.quiet_epoch);
            self.retired.push(RetireRecord {
                entry: i,
                epoch: self.quiet_epoch,
            });
        }
        Ok(())
    }

    /// Reclaims retired code whose grace has expired: two quiet q_E
    /// epochs after retirement with no execute active (design 6.6).
    ///
    /// Returns the number of entries reclaimed.
    // CEP:WHAT Runs the grace-expiry sweep over the retire queue.
    // CEP:WHY Invariant 7: reclamation happens only after grace expiry;
    //        env_destroy joins the same protocol.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(|retired| + |codes|).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    // CEP:ID: KERNELIS-a17
    pub fn collect_grace(&mut self) -> usize {
        if self.active_executes != 0 {
            return 0;
        }
        let cutoff = self.quiet_epoch;
        let due: Vec<u32> = self
            .retired
            .iter()
            .filter(|r| cutoff.saturating_sub(r.epoch) >= 2)
            .filter_map(|r| self.codes.get(r.entry))
            .filter(|c| c.retired_at.is_some())
            .map(|c| c.handle)
            .collect();
        let n = due.len();
        for h in due {
            self.handles.retire(h);
        }
        self.codes
            .retain(|c| c.retired_at.is_none() || cutoff.saturating_sub(c.retired_at.unwrap_or(0)) < 2);
        let pending: Vec<RetireRecord> = self.retired.iter().copied().collect();
        self.retired.clear();
        for r in pending {
            let keep = self
                .codes
                .get(r.entry)
                .map(|c| c.retired_at == Some(r.epoch))
                .unwrap_or(false);
            if keep {
                self.retired.push(r);
            }
        }
        self.reclaimed += n as u64;
        n
    }

    /// Whether a code handle still resolves to a live (non-retired)
    /// entry; execute requires this.
    // CEP:WHAT Resolves a code handle to its cache entry.
    // CEP:WHY Executing retired code must be rejected at the boundary;
    //        unknown handles are the same host-domain error.
    // CEP:STATUS complete
    // CEP:FAILURE ErrEnv for unknown or retired handles.
    // CEP:ASSUMES None.
    // CEP:COST O(|codes|) lookup by handle.
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn live_code(&self, handle: u32) -> Result<&CodeEntry, Failure> {
        match self.handles.lookup(handle) {
            Some(HandlePayload::Code(m)) => self
                .codes
                .iter()
                .find(|c| c.handle == handle && c.retired_at.is_none())
                .map(|c| {
                    let _ = m;
                    c
                })
                .ok_or_else(|| {
                    failure(Status::ErrEnv, 0, handle as u64, "code handle is retired")
                }),
            _ => Err(failure(Status::ErrEnv, 0, handle as u64, "unknown code handle")),
        }
    }

    /// Registers an installed code entry and returns its handle.
    // CEP:WHAT Inserts a compiled unit into the code cache.
    // CEP:WHY Compile completes only here: the handle exists after full
    //        install (T1 install atomicity, invariant 7 reuse).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Called once per successful compile.
    // CEP:COST O(1) amortized.
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn install_code(
        &mut self,
        entry_method: u32,
        program: Arc<Program>,
        exec: Arc<Executor>,
        fallback_methods: usize,
        alloc_sites: Vec<u32>,
    ) -> u32 {
        let handle = self.handles.alloc(HandlePayload::Code(entry_method));
        self.codes.push(CodeEntry {
            handle,
            entry_method,
            program,
            exec,
            fallback_methods,
            alloc_sites,
            retired_at: None,
        });
        handle
    }

    /// The lease check for object-valued results (design 6.3).
    ///
    /// A heap reference is usable only while no newer execute started,
    /// unless its offset was pinned. Value immediates always pass.
    // CEP:WHAT Validates a leased object value.
    // CEP:WHY Arena reset and the next execute invalidate leases; hosts
    //        holding results across executes must pin (invariant 4).
    // CEP:STATUS complete
    // CEP:FAILURE ErrLease for dead unpinned leases.
    // CEP:ASSUMES None.
    // CEP:COST O(|pins|).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    // CEP:ID: KERNELIS-a18
    pub fn check_lease(&self, v: vortex_nv1::Value) -> Result<(), Failure> {
        let Some(off) = v.as_heap_ref() else {
            return Ok(());
        };
        if self.pins.contains(&off) {
            return Ok(());
        }
        if self.lease_epoch != self.lease_issued {
            return Err(failure(
                Status::ErrLease,
                0,
                off,
                "object lease died at the next execute; pin it to keep it",
            ));
        }
        Ok(())
    }

    /// Pins an object value: its offset survives later executes
    /// (design 6.3 `vortex_value_pin`; pinned values are copied out).
    // CEP:WHAT Pins a leased object value.
    // CEP:WHY The lease contract needs an explicit extension mechanism.
    // CEP:STATUS complete
    // CEP:FAILURE ErrArgs for non-reference values; ErrLease for values
    //        whose lease is already dead.
    // CEP:ASSUMES None.
    // CEP:COST O(|pins|).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    // CEP:ID: KERNELIS-a19
    pub fn pin_value(&mut self, v: vortex_nv1::Value) -> Result<u32, Failure> {
        self.check_lease(v)?;
        let Some(off) = v.as_heap_ref() else {
            return Err(failure(
                Status::ErrArgs,
                0,
                v.bits(),
                "pin applies to object references only",
            ));
        };
        self.pins.push(off);
        Ok(self.handles.alloc(HandlePayload::Pin(off)))
    }

    /// The exception pool of the preallocated throw path (design 6.4).
    // CEP:WHAT Accesses the exception pool.
    // CEP:WHY The boundary draws and releases records here; tests read
    //        the watermark to verify the exhaustion conversion.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn exception_pool(&mut self) -> &mut ExceptionPool {
        &mut self.pool
    }

    /// Destroys the environment: joins the grace protocol (reclaims
    /// everything still resident), then marks the state destroyed
    /// (design 6.6). Every later entry returns ErrEnv.
    // CEP:WHAT Destroys the environment after grace expiry.
    // CEP:WHY Invariant 7: destroy waits for grace; the state machine
    //        ends at destroyed and rejects from there.
    // CEP:STATUS complete
    // CEP:FAILURE ErrEnv while executes are still active.
    // CEP:ASSUMES None.
    // CEP:COST O(|codes| + |retired|).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    // CEP:ID: KERNELIS-a20
    pub fn destroy(&mut self) -> Result<(), Failure> {
        if self.active_executes != 0 {
            return Err(failure(
                Status::ErrEnv,
                0,
                0,
                "destroy with active executes; exit them first",
            ));
        }
        self.quiet_epoch = self.quiet_epoch.wrapping_add(1);
        for c in self.codes.drain(..) {
            self.handles.retire(c.handle);
        }
        self.retired.clear();
        self.reclaimed += 1;
        self.state = EnvState::Destroyed;
        Ok(())
    }
}

// CEP:FILE crates/vortex-passes-driver/src/runtime_mech.rs
// CEP:WHAT The JIT runtime mechanisms that were missing from the wave:
//        lazy compilation (catalogue 238), adaptive optimization hooks
//        (239), the background compilation queue with priority classes
//        (236/237), and the inline-cache miss and patching flow (240).
// CEP:WHY These mechanisms are wrapped or modeled here rather than
//        duplicated from vortex-tier, vortex-runtime, vortex-t0 and
//        vortex-t4; the OSR and bailout mapping live in crate::osr.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every constructor and step function is total and returns a
//        typed error (MappingError, BailoutError) on violated invariants;
//        no function panics on inputs that satisfy the documented
//        preconditions.
// CEP:ASSUMES Interpreter frames are modeled as the LiveValue vector of
//        this module; tier targets are the two optimized tiers T2 and T4.
// CEP:COST Mapping build O(live values); queue and hook updates O(1)
//        amortized; IC step O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-driver
//! JIT runtime mechanisms: lazy, adaptive, background, IC patching.

use std::collections::HashMap;

// ---------------------------------------------------------------------------
// Lazy compilation (catalogue 238)
// ---------------------------------------------------------------------------

/// The action demanded when execution reaches a lazily compiled method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LazyAction {
    /// The method has no code yet: compile it now, then run.
    CompileNow {
        /// The method to compile.
        method: u32,
    },
    /// Installed code exists: run it.
    Ready,
}

/// Compile-on-first-call plan over a fixed method space (catalogue 238).
#[derive(Debug, Clone)]
pub struct LazyPlan {
    /// Methods that have been compiled at least once.
    compiled: HashMap<u32, u64>,
    /// Total CompileNow decisions issued so far.
    pub compilations: u64,
}

impl LazyPlan {
    /// A fresh lazy plan over an empty method set.
    // CEP:WHAT Creates an empty lazy plan.
    // CEP:WHY Lazy compilation starts with nothing compiled.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn new() -> LazyPlan {
        LazyPlan {
            compiled: HashMap::new(),
            compilations: 0,
        }
    }

    /// Records one entry into `method` and decides the action.
    // CEP:WHAT Returns CompileNow exactly once per method (the first
    //        entry) and Ready afterwards.
    // CEP:WHY catalogue 238: compile only when needed; repeated entries
    //        must not recompile.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; the decision is a pure function of the
    //            compiled set.
    // CEP:ASSUMES None.
    // CEP:COST O(1) amortized.
    // CEP:ID: JIT-a246
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn enter(&mut self, method: u32) -> LazyAction {
        let first = self.compiled.insert(method, 1).is_none();
        if first {
            self.compilations += 1;
            LazyAction::CompileNow { method }
        } else {
            LazyAction::Ready
        }
    }

    /// Whether the method has been compiled at least once.
    // CEP:WHAT Reports the compiled state of one method.
    // CEP:WHY Tests and the integrator inspect the plan without entries.
    // CEP:STATUS complete
    // CEP:FAILURE False for methods never entered.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn is_compiled(&self, method: u32) -> bool {
        self.compiled.contains_key(&method)
    }
}

impl Default for LazyPlan {
    // CEP:WHAT Provides the empty default plan.
    // CEP:WHY Clippy requests a Default impl alongside new.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    fn default() -> LazyPlan {
        LazyPlan::new()
    }
}

// ---------------------------------------------------------------------------
// Adaptive optimization hooks (catalogue 239)
// ---------------------------------------------------------------------------

/// Counter thresholds feeding tier decisions (T0 6.10 defaults).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdaptiveThresholds {
    /// Method invocations before a promotion hint.
    pub method_calls: u64,
    /// Loop back-edges before a loop promotion hint.
    pub loop_iters: u64,
}

impl Default for AdaptiveThresholds {
    // CEP:WHAT Provides the T0 6.10 default thresholds.
    // CEP:WHY The hooks must match the interpreter's documented defaults.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    fn default() -> AdaptiveThresholds {
        AdaptiveThresholds {
            method_calls: 1000,
            loop_iters: 100,
        }
    }
}

/// A tier decision hint produced by the adaptive hooks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TierHint {
    /// The method crossed its call threshold; promote to T2.
    Method {
        /// The hot method.
        method: u32,
    },
    /// The loop crossed its back-edge threshold; OSR entry (catalogue 230).
    Loop {
        /// The method containing the loop.
        method: u32,
        /// The loop-header pc.
        header_pc: usize,
    },
}

/// Adaptive hook state: counters per method and per loop.
#[derive(Debug, Default, Clone)]
pub struct AdaptiveHooks {
    /// Counter thresholds.
    pub thresholds: AdaptiveThresholds,
    /// Invocation counters per method.
    invocations: HashMap<u32, u64>,
    /// Back-edge counters per (method, header pc).
    loops: HashMap<(u32, usize), u64>,
}

impl AdaptiveHooks {
    /// Fresh hooks with the default thresholds.
    // CEP:WHAT Creates hooks with the default thresholds.
    // CEP:WHY The default is the documented T0 policy.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn new() -> AdaptiveHooks {
        AdaptiveHooks::default()
    }

    /// Records one execution observation and returns the tier hint.
    // CEP:WHAT Adds invocations and loop iterations to the counters and
    //        returns the promotion hint exactly when a threshold is first
    //        crossed (subsequent observations at the same counts are
    //        silent until reset, mirroring the controller's monotonic
    //        advance).
    // CEP:WHY catalogue 239: re-optimize based on evolving profiles; the
    //        hint feeds the tier controller, it never installs code itself.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; saturation is documented wrap-free (u64
    //            counters, inputs are bounded by the caller).
    // CEP:ASSUMES Inputs are non-negative observations.
    // CEP:COST O(1) amortized.
    // CEP:ID: JIT-a247
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn note(
        &mut self,
        method: u32,
        invocations: u64,
        loop_header: usize,
        iterations: u64,
    ) -> Option<TierHint> {
        let before_loops = *self.loops.entry((method, loop_header)).or_insert(0);
        let after_loops = before_loops.saturating_add(iterations);
        self.loops.insert((method, loop_header), after_loops);
        let before_calls = *self.invocations.entry(method).or_insert(0);
        let after_calls = before_calls.saturating_add(invocations);
        self.invocations.insert(method, after_calls);
        let t = self.thresholds;
        if before_loops < t.loop_iters && after_loops >= t.loop_iters {
            return Some(TierHint::Loop {
                method,
                header_pc: loop_header,
            });
        }
        if before_calls < t.method_calls && after_calls >= t.method_calls {
            return Some(TierHint::Method { method });
        }
        None
    }

    /// The observed invocation counter of a method.
    // CEP:WHAT Reads one invocation counter.
    // CEP:WHY Tests and integrators inspect hook state.
    // CEP:STATUS complete
    // CEP:FAILURE Zero for untracked methods.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn invocations(&self, method: u32) -> u64 {
        self.invocations.get(&method).copied().unwrap_or(0)
    }

    /// The observed back-edge counter of one loop.
    // CEP:WHAT Reads one loop counter.
    // CEP:WHY Tests and integrators inspect hook state.
    // CEP:STATUS complete
    // CEP:FAILURE Zero for untracked loops.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn loop_iterations(&self, method: u32, header_pc: usize) -> u64 {
        self.loops.get(&(method, header_pc)).copied().unwrap_or(0)
    }
}

// ---------------------------------------------------------------------------
// Background compilation queue (catalogue 236/237)
// ---------------------------------------------------------------------------

/// The scheduling class of one compile job (catalogue 237).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobPriority {
    /// High priority: compiled in the background by the worker pool.
    High,
    /// Lower priority: compiled synchronously at the next safepoint.
    Low,
}

/// The queue that receives a job per its priority class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueClass {
    /// Goes to the background queue drained by workers (catalogue 236).
    Background,
    /// Runs synchronously on the requesting thread (catalogue 237).
    Synchronous,
}

/// One pending compilation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompileJob {
    /// The method to compile.
    pub method: u32,
    /// The target tier.
    pub tier: TierTarget,
    /// The arrival sequence number (FIFO order within a class).
    pub seq: u64,
}

/// A model of the tier controller's compilation queue with the catalogue
/// 237 priority split: high-priority methods compile in the background,
/// the rest synchronously.
#[derive(Debug, Default, Clone)]
pub struct CompileQueue {
    background: std::collections::VecDeque<CompileJob>,
    synchronous: Vec<CompileJob>,
    next_seq: u64,
    /// Background jobs handed out so far.
    pub dispatched: usize,
    /// Synchronous jobs handed out so far.
    pub synced: usize,
}

impl CompileQueue {
    /// An empty queue.
    // CEP:WHAT Creates an empty compilation queue.
    // CEP:WHY The queue starts empty at every controller reset.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn new() -> CompileQueue {
        CompileQueue::default()
    }

    /// The queue class of a priority (catalogue 237 rule).
    // CEP:WHAT Maps a job priority to its queue class.
    // CEP:WHY High priority compiles in the background; the rest compile
    //        synchronously (catalogue item 237 wording).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn class_of(priority: JobPriority) -> QueueClass {
        match priority {
            JobPriority::High => QueueClass::Background,
            JobPriority::Low => QueueClass::Synchronous,
        }
    }

    /// Enqueues one compile job into the queue its priority selects.
    // CEP:WHAT Appends the job with the next sequence number.
    // CEP:WHY The controller's request path is modeled here for the
    //        driver; the real queue lives in vortex-tier::controller.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn enqueue(&mut self, priority: JobPriority, method: u32, tier: TierTarget) {
        let job = CompileJob {
            method,
            tier,
            seq: self.next_seq,
        };
        self.next_seq += 1;
        match Self::class_of(priority) {
            QueueClass::Background => self.background.push_back(job),
            QueueClass::Synchronous => self.synchronous.push(job),
        }
    }

    /// Dequeues the next background job in FIFO order.
    // CEP:WHAT Pops the oldest background job.
    // CEP:WHY Workers drain the background queue one job at a time.
    // CEP:STATUS complete
    // CEP:FAILURE None when the background queue is empty.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn next_background(&mut self) -> Option<CompileJob> {
        let job = self.background.pop_front();
        if job.is_some() {
            self.dispatched += 1;
        }
        job
    }

    /// Takes every pending synchronous job, oldest first.
    // CEP:WHAT Drains the synchronous class in arrival order.
    // CEP:WHY catalogue 237: low-priority methods compile synchronously
    //        instead of occupying worker threads.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; an empty class yields an empty vector.
    // CEP:ASSUMES None.
    // CEP:COST O(k) for k pending synchronous jobs.
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn take_synchronous(&mut self) -> Vec<CompileJob> {
        let jobs = std::mem::take(&mut self.synchronous);
        self.synced += jobs.len();
        jobs
    }

    /// Pending job counts per class (background, synchronous).
    // CEP:WHAT Reports the pending counts of both classes.
    // CEP:WHY Budget checks and tests inspect the backlog.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn pending(&self) -> (usize, usize) {
        (self.background.len(), self.synchronous.len())
    }
}

// ---------------------------------------------------------------------------
// Inline cache miss handling and patching (catalogue 240)
// ---------------------------------------------------------------------------

/// The observed state of one patchable call site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatchState {
    /// No dispatch observed yet.
    Uninitialized,
    /// One observed key with its resolved target.
    Monomorphic {
        /// The observed key (callee index or receiver shape).
        key: u32,
        /// The resolved dispatch target.
        target: u32,
    },
    /// Up to four observed keys (T0 6.5 polymorphic limit).
    Polymorphic {
        /// The observed (key, target) pairs, insertion-ordered.
        entries: Vec<(u32, u32)>,
    },
    /// More than four observed keys: leave compiled code.
    Megamorphic,
}

/// The action the patching flow demands after one observation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatchAction {
    /// No change (cache hit).
    Keep,
    /// Bind the first target into the site.
    Bind {
        /// The observed key.
        key: u32,
        /// The resolved target.
        target: u32,
    },
    /// Widen the inline cache with one more entry.
    Widen {
        /// The new (key, target) entry.
        entry: (u32, u32),
    },
    /// Patch compiled code at the site to the new target (catalogue 240).
    PatchCompiled {
        /// The site to patch.
        site: u64,
        /// The new target.
        target: u32,
    },
    /// Deoptimize the site back to the interpreter (megamorphic).
    Deoptimize {
        /// The site to deoptimize.
        site: u64,
    },
}

/// Steps the patching flow for one call-site observation.
// CEP:WHAT Classifies the observation against the current state and
//        returns the next state and the demanded action: hits keep the
//        state, first observations bind, new keys widen, overflow at the
//        four-entry limit deoptimizes the site, and a compiled site that
//        observes a new target while monomorphic demands a code patch.
// CEP:WHY catalogue 240: patch call sites when new types are observed; the
//        flow must be total over every (state, observation) pair.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; every state and key combination yields a
//            defined action (totality is asserted by tests and the z3
//            proof for the mapping it consumes).
// CEP:ASSUMES `site` identifies the machine-code site for patch actions;
//        `resolved` is the dispatch target the runtime looked up.
// CEP:COST O(state entries) bounded by the four-entry limit.
// CEP:ID: JIT-a248
// CEP:EVIDENCE cargo test -p vortex-passes-driver
pub fn ic_step(
    site: u64,
    state: &PatchState,
    observed: u32,
    resolved: u32,
) -> (PatchState, PatchAction) {
    match state {
        PatchState::Uninitialized => (
            PatchState::Monomorphic {
                key: observed,
                target: resolved,
            },
            PatchAction::Bind {
                key: observed,
                target: resolved,
            },
        ),
        PatchState::Monomorphic { key, target } => {
            if *key == observed {
                (state.clone(), PatchAction::Keep)
            } else {
                let entries = vec![(*key, *target), (observed, resolved)];
                (
                    PatchState::Polymorphic { entries },
                    PatchAction::PatchCompiled {
                        site,
                        target: resolved,
                    },
                )
            }
        }
        PatchState::Polymorphic { entries } => {
            if entries.iter().any(|(k, _)| *k == observed) {
                (state.clone(), PatchAction::Keep)
            } else if entries.len() < 4 {
                let mut next = entries.clone();
                next.push((observed, resolved));
                (
                    PatchState::Polymorphic { entries: next },
                    PatchAction::Widen {
                        entry: (observed, resolved),
                    },
                )
            } else {
                (PatchState::Megamorphic, PatchAction::Deoptimize { site })
            }
        }
        PatchState::Megamorphic => (state.clone(), PatchAction::Deoptimize { site }),
    }
}

pub use crate::osr::{
    build_osr_map, check_bailout_totality, osr_entries, osr_transfer, BailoutError, InterpFrame,
    LiveValue, LoopHeat, MappingError, OptimizedFrame, OsrMap, OsrPoint, TierTarget,
};

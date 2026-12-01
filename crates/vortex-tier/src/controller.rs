// CEP:FILE crates/vortex-tier/src/controller.rs
// CEP:WHAT The tier controller: per-function tier state machine, hotness
//        metrics with adaptive thresholds, a hotness-over-cost priority
//        queue, a worker thread pool with cooperative cancellation, and
//        deopt demotion (tier design 6.3-6.10; cancellation design
//        6.3-6.7).
// CEP:WHY Tier transitions amortize compile cost over execution benefit;
//        the controller is the single authority for what runs where.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE All request state transitions are atomic compare-and-swap;
//        cancellation is idempotent and can never corrupt a completed
//        install.
// CEP:ASSUMES One controller instance owns its code cache.
// CEP:COST O(1) per event; worker cost bounded by the request size.
// CEP:EVIDENCE cargo test -p vortex-tier
//! Tier controller with worker pool.

use crate::budget::{CheckpointAction, CompileBudget};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

/// Compilation tiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    /// Speculative register interpreter.
    T0,
    /// Copy-and-patch baseline.
    T1,
    /// O(1) passes.
    T2,
    /// O(n) passes.
    T3,
    /// O(n^2) passes.
    T4,
    /// Full optimization.
    T5,
}

impl Tier {
    /// The hotness threshold for promotion to the next tier (6.6).
    // CEP:WHAT Returns the promotion threshold out of this tier.
    // CEP:WHY 6.6 fixes the thresholds at 100 through 1,000,000.
    // CEP:STATUS complete
    // CEP:FAILURE None at T5 (no promotion exists).
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier
    pub fn threshold_to_next(self) -> Option<u64> {
        match self {
            Tier::T0 => Some(100),
            Tier::T1 => Some(1_000),
            Tier::T2 => Some(10_000),
            Tier::T3 => Some(100_000),
            Tier::T4 => Some(1_000_000),
            Tier::T5 => None,
        }
    }

    /// The next higher tier.
    // CEP:WHAT Returns the promotion target.
    // CEP:WHY Monotonic promotion walks the taxonomy in order.
    // CEP:STATUS complete
    // CEP:FAILURE None at T5.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier
    pub fn next(self) -> Option<Tier> {
        match self {
            Tier::T0 => Some(Tier::T1),
            Tier::T1 => Some(Tier::T2),
            Tier::T2 => Some(Tier::T3),
            Tier::T3 => Some(Tier::T4),
            Tier::T4 => Some(Tier::T5),
            Tier::T5 => None,
        }
    }
}

/// Request lifecycle states (cancellation design 6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ReqState {
    /// Waiting in the queue.
    Queued = 0,
    /// Assigned to a worker.
    Compiling = 1,
    /// Cancel flag set while compiling.
    CancellationRequested = 2,
    /// Cleanup in progress.
    Cancelling = 3,
    /// Cancelled before completion.
    Cancelled = 4,
    /// Passes finished.
    Completed = 5,
    /// Code installed.
    Installed = 6,
}

/// Per-function controller state.
#[derive(Debug, Clone)]
pub struct FunctionState {
    /// Current tier.
    pub tier: Tier,
    /// Invocation count.
    pub invocations: u64,
    /// Loop iterations observed.
    pub loop_iterations: u64,
    /// Deoptimization count.
    pub deopts: u32,
}

/// One compilation request.
#[derive(Debug, Clone)]
pub struct Request {
    /// Unique id.
    pub id: u64,
    /// Method to compile.
    pub method: u32,
    /// Target tier.
    pub tier: Tier,
    /// Shared lifecycle state.
    pub state: Arc<AtomicU8>,
    /// Shared cancellation flag.
    pub cancel: Arc<AtomicBool>,
    /// Model IR size for the simulated compile.
    pub nodes: usize,
}

impl Request {
    /// The current lifecycle state.
    // CEP:WHAT Loads the request state.
    // CEP:WHY Tests and the controller poll this.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier
    pub fn state(&self) -> ReqState {
        match self.state.load(Ordering::Acquire) {
            1 => ReqState::Compiling,
            2 => ReqState::CancellationRequested,
            3 => ReqState::Cancelling,
            4 => ReqState::Cancelled,
            5 => ReqState::Completed,
            6 => ReqState::Installed,
            _ => ReqState::Queued,
        }
    }
}

/// Compile deadline policy applied to subsequently enqueued requests
/// (Kernelis 6.7 owned amendment). Raw parameters; the quantum cap
/// (quantum x expected_checkpoints <= 10% of the budget) is applied by
/// `CompileBudget::new` at enqueue time.
pub(crate) struct DeadlinePolicy {
    /// Total budget in ticks.
    pub(crate) budget_ticks: u64,
    /// Requested checkpoint quantum before the cap.
    pub(crate) requested_quantum: u64,
    /// Expected checkpoint count used for the cap (B_k).
    pub(crate) expected_checkpoints: u64,
    /// Host opt-in: install expired compilations.
    pub(crate) install_on_timeout: bool,
}

/// Queue entry: higher hotness-over-cost first (6.8); ties resolve by
/// submission sequence. The queue is a sorted Vec, so no ordering traits
/// are derived on foreign-ish fields.
#[derive(Debug)]
pub(crate) struct QueueEntry {
    pub(crate) priority: f64,
    pub(crate) seq: u64,
    pub(crate) request: Request,
    /// Deadline budget attached at enqueue time; None when no deadline
    /// policy is active (pre-amendment unbounded compile).
    pub(crate) budget: Option<CompileBudget>,
}

/// Shared controller internals accessible to same-crate extension
/// modules (forcing hooks read the seal flag and TA set).
pub(crate) struct Inner {
    /// Per-function tier state.
    pub(crate) functions: HashMap<u32, FunctionState>,
    /// Next request id.
    pub(crate) next_id: u64,
    /// Submission sequence for queue tie-breaking.
    pub(crate) seq: u64,
    /// Sealed recording mode: adaptive thresholds freeze (Chronon 6.6).
    pub(crate) sealed: bool,
    /// Functions running in TA mode with a logical tier (Dualis 6.6).
    pub(crate) ta_methods: HashSet<u32>,
    /// Compile deadline policy for subsequent requests (Kernelis 6.7).
    pub(crate) deadline: Option<DeadlinePolicy>,
}

/// Controller state.
pub struct Controller {
    pub(crate) inner: Arc<Mutex<Inner>>,
    pub(crate) queue: Arc<Mutex<Vec<QueueEntry>>>,
    pub(crate) cache: Arc<RwLock<HashMap<u32, Tier>>>,
    pub(crate) backlog: Arc<AtomicUsize>,
    shutdown: Arc<AtomicBool>,
    workers: Vec<std::thread::JoinHandle<()>>,
}

impl Controller {
    /// Starts a controller with `workers` compiler threads.
    // CEP:WHAT Spawns the worker pool.
    // CEP:WHY 6.8: the queue is processed by a pool of compiler threads.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(workers).
    // CEP:EVIDENCE cargo test -p vortex-tier
    pub fn new(workers: usize) -> Controller {
        let queue = Arc::new(Mutex::new(Vec::new()));
        let shutdown = Arc::new(AtomicBool::new(false));
        let cache = Arc::new(RwLock::new(HashMap::new()));
        let backlog = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();
        for _ in 0..workers.max(1) {
            let queue = queue.clone();
            let cache = cache.clone();
            let shutdown = shutdown.clone();
            let backlog = backlog.clone();
            handles.push(std::thread::spawn(move || {
                worker_loop(queue, cache, shutdown, backlog)
            }));
        }
        Controller {
            inner: Arc::new(Mutex::new(Inner {
                functions: HashMap::new(),
                next_id: 0,
                seq: 0,
                sealed: false,
                ta_methods: HashSet::new(),
                deadline: None,
            })),
            queue,
            cache,
            backlog,
            shutdown,
            workers: handles,
        }
    }

    /// The installed tier of a method.
    // CEP:WHAT Reads the code cache.
    // CEP:WHY Dispatch uses the installed tier.
    // CEP:STATUS complete
    // CEP:FAILURE None before installation.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier
    pub fn installed_tier(&self, method: u32) -> Option<Tier> {
        self.cache.read().expect("cache lock").get(&method).copied()
    }

    /// Records execution and returns a request when the function turns
    /// hot enough to promote (6.6). In sealed recording mode threshold-
    /// driven promotion is disabled (Chronon 6.6 decision-forcing:
    /// replay installs at recorded points via the forcing hooks), so the
    /// hotness counters still advance but no request is produced.
    // CEP:WHAT Updates hotness and enqueues a promotion when due.
    // CEP:WHY Transition policy: Hotness(f) >= Threshold(T_k); sealed
    //        recording freezes adaptive promotion entirely.
    // CEP:STATUS complete
    // CEP:FAILURE None when no promotion is due, when sealed mode is
    //            active, or when a promotion is already in flight.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier
    // CEP:ID: JIT-a60
    pub fn note_execution(
        &self,
        method: u32,
        invocations: u64,
        loop_iterations: u64,
    ) -> Option<Request> {
        // Phase 1: update hotness and decide the promotion under the
        // controller lock; the tier advances here so the next promotion
        // compares against the new threshold (monotonic taxonomy, 6.6).
        let (hotness, seq, id, next, budget) = {
            let mut inner = self.inner.lock().expect("controller lock");
            let sealed = inner.sealed;
            let fs = inner.functions.entry(method).or_insert(FunctionState {
                tier: Tier::T0,
                invocations: 0,
                loop_iterations: 0,
                deopts: 0,
            });
            fs.invocations += invocations;
            fs.loop_iterations += loop_iterations;
            let hotness = fs.invocations + 10 * fs.loop_iterations;
            // Sealed recording: decisions come through the forcing
            // hooks, never from adaptive thresholds (Chronon 6.6).
            if sealed {
                return None;
            }
            let next = fs.tier.next()?;
            let base = fs.tier.threshold_to_next().unwrap_or(u64::MAX);
            // Adaptive thresholds: backlog raises the bar (6.6).
            let backlog = self.backlog.load(Ordering::Relaxed) as u64;
            let effective = base.saturating_mul(1 + backlog / 1000);
            if hotness < effective {
                return None;
            }
            fs.tier = next;
            let id = inner.next_id;
            inner.next_id += 1;
            inner.seq += 1;
            // Attach the compile deadline (Kernelis 6.7): the quantum
            // cap is applied by CompileBudget::new at enqueue time.
            let budget = inner.deadline.as_ref().map(|p| {
                let mut b =
                    CompileBudget::new(p.budget_ticks, p.requested_quantum, p.expected_checkpoints);
                b.install_on_timeout = p.install_on_timeout;
                b
            });
            (hotness, inner.seq, id, next, budget)
        };
        // Phase 2: enqueue with hotness-over-cost priority (6.8).
        let request = Request {
            id,
            method,
            tier: next,
            state: Arc::new(AtomicU8::new(ReqState::Queued as u8)),
            cancel: Arc::new(AtomicBool::new(false)),
            nodes: 200,
        };
        let priority = hotness as f64 / (request.nodes as f64).max(1.0);
        self.queue.lock().expect("queue lock").push(QueueEntry {
            priority,
            seq,
            request: request.clone(),
            budget,
        });
        self.backlog.fetch_add(1, Ordering::Relaxed);
        Some(request)
    }

    /// Demotes a method after deoptimization (6.6 demotion).
    // CEP:WHAT Steps the tier down, keeping hotness.
    // CEP:WHY Deopt falls back to T_{k-1} without resetting hotness.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier
    pub fn demote(&self, method: u32) {
        let mut inner = self.inner.lock().expect("controller lock");
        if let Some(fs) = inner.functions.get_mut(&method) {
            fs.deopts += 1;
            fs.tier = match fs.tier {
                Tier::T0 => Tier::T0,
                other => tier_from_ordinal(other as u8 - 1),
            };
        }
        // The demoted code leaves the cache until recompiled.
        self.cache.write().expect("cache lock").remove(&method);
    }

    /// The current tier a method would run at.
    // CEP:WHAT Reports the function's tier.
    // CEP:WHY Tests and dispatch read the tier.
    // CEP:STATUS complete
    // CEP:FAILURE T0 for unknown functions.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier
    pub fn tier_of(&self, method: u32) -> Tier {
        self.inner
            .lock()
            .expect("controller lock")
            .functions
            .get(&method)
            .map(|fs| fs.tier)
            .unwrap_or(Tier::T0)
    }

    /// Pending request count.
    // CEP:WHAT Reports the queue backlog.
    // CEP:WHY Backpressure math and tests read the backlog.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier
    pub fn queue_len(&self) -> usize {
        self.queue.lock().expect("queue lock").len()
    }

    /// Requests cancellation; idempotent (race 2 of 6.7).
    // CEP:WHAT Sets the cancel flag and requests the state transition.
    // CEP:WHY Multiple cancellers must converge on one outcome.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; completed requests are unaffected.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier
    pub fn cancel(&self, request: &Request) {
        request.cancel.store(true, Ordering::Release);
        // Only a Compiling request moves to CancellationRequested; a
        // completed one is left alone (race 1 of 6.7).
        let _ = request.state.compare_exchange(
            ReqState::Compiling as u8,
            ReqState::CancellationRequested as u8,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    }

    /// Sets the compile deadline policy applied to subsequently enqueued
    /// requests (Kernelis 6.7 owned cancellation amendment): every
    /// interruption checkpoint evaluates the deadline, the checkpoint
    /// quantum is capped so quantum x expected_checkpoints stays within
    /// 10% of the budget, and a compilation whose deadline expired
    /// before COMPLETED is quarantined (not installed) unless the host
    /// opted into install-on-timeout.
    // CEP:WHAT Configures deadline enforcement for future compiles.
    // CEP:WHY Kernelis 6.7: worst-case overshoot is one capped quantum
    //        and timed-out compilations never install silently.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; degenerate inputs clamp inside
    //            CompileBudget::new.
    // CEP:ASSUMES Ticks are the deterministic compile clock (one tick
    //            per checkpoint quantum of simulated work).
    // CEP:COST O(1).
    // CEP:ID: JIT-z05
    // CEP:EVIDENCE cargo test -p vortex-tier
    pub fn set_deadline_policy(
        &self,
        budget_ticks: u64,
        requested_quantum: u64,
        expected_checkpoints: u64,
        install_on_timeout: bool,
    ) {
        self.inner.lock().expect("controller lock").deadline = Some(DeadlinePolicy {
            budget_ticks,
            requested_quantum,
            expected_checkpoints,
            install_on_timeout,
        });
    }

    /// Clears the deadline policy: subsequent compiles run unbounded
    /// (the pre-amendment behavior). In-flight requests keep the budget
    /// they were enqueued with.
    // CEP:WHAT Removes deadline enforcement.
    // CEP:WHY Hosts opt in per recording/session; unsetting restores
    //        the plain cancellation behavior.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier
    pub fn clear_deadline_policy(&self) {
        self.inner.lock().expect("controller lock").deadline = None;
    }

    /// Whether deadline enforcement is active for new requests.
    // CEP:WHAT Reports the deadline policy presence.
    // CEP:WHY Hosts and tests assert the amendment is wired.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier
    pub fn deadline_enforced(&self) -> bool {
        self.inner
            .lock()
            .expect("controller lock")
            .deadline
            .is_some()
    }

    /// Waits until a request reaches Installed or Cancelled.
    // CEP:WHAT Polls the request state with a deadline.
    // CEP:WHY Tests and the runtime need a bounded wait.
    // CEP:STATUS complete
    // CEP:FAILURE False on timeout.
    // CEP:ASSUMES None.
    // CEP:COST O(polls).
    // CEP:EVIDENCE cargo test -p vortex-tier
    pub fn wait_done(&self, request: &Request, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            match request.state() {
                ReqState::Installed | ReqState::Cancelled => return true,
                // Queued, Compiling, CancellationRequested, Cancelling, and
                // Completed all keep the caller waiting.
                _ => {
                    let _ = request.state;
                }
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Shuts the worker pool down.
    // CEP:WHAT Signals workers and joins them.
    // CEP:WHY Clean teardown for tests and process exit.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(workers).
    // CEP:EVIDENCE cargo test -p vortex-tier
    pub fn shutdown(mut self) {
        self.shutdown.store(true, Ordering::Release);
        for h in self.workers.drain(..) {
            let _ = h.join();
        }
    }
}

/// The worker loop: dequeue, compile with interruption points, install.
// CEP:WHAT Processes queued requests until shutdown.
// CEP:WHY 6.5: interruption points check the cancel flag between passes.
// CEP:STATUS complete
// CEP:FAILURE Cancelled requests clean up and become Cancelled.
// CEP:ASSUMES None.
// CEP:COST Bounded by request work.
// CEP:ID: JIT-a61
// CEP:EVIDENCE cargo test -p vortex-tier
fn worker_loop(
    queue: Arc<Mutex<Vec<QueueEntry>>>,
    cache: Arc<RwLock<HashMap<u32, Tier>>>,
    shutdown: Arc<AtomicBool>,
    backlog: Arc<AtomicUsize>,
) {
    loop {
        if shutdown.load(Ordering::Acquire) {
            return;
        }
        let popped = {
            let mut q = queue.lock().expect("queue lock");
            if q.is_empty() {
                None
            } else {
                // Highest hotness-over-cost first; ties by submission seq.
                q.sort_by(|a, b| {
                    b.priority
                        .partial_cmp(&a.priority)
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then(a.seq.cmp(&b.seq))
                });
                Some(q.remove(0))
            }
        };
        match popped {
            None => {
                std::thread::sleep(Duration::from_millis(2));
            }
            Some(entry) => {
                let req = entry.request;
                // QUEUED -> COMPILING (CAS per design 6.3).
                let claimed = req
                    .state
                    .compare_exchange(
                        ReqState::Queued as u8,
                        ReqState::Compiling as u8,
                        Ordering::AcqRel,
                        Ordering::Acquire,
                    )
                    .is_ok();
                if !claimed {
                    backlog.fetch_sub(1, Ordering::Relaxed);
                    continue;
                }
                // Compile with interruption points every 100 nodes,
                // evaluating the compile deadline at every checkpoint
                // when a budget is attached (Kernelis 6.7).
                let mut budget = entry.budget;
                let finished = compile_with_checkpoints(&req, &mut budget);
                if !finished {
                    // Cancelled or quarantined (deadline expired without
                    // install-on-timeout): cleanup to CANCELLED and
                    // install nothing — a quarantined compile never
                    // leaves a code handle behind.
                    let _ = req.state.compare_exchange(
                        ReqState::Compiling as u8,
                        ReqState::Cancelling as u8,
                        Ordering::AcqRel,
                        Ordering::Acquire,
                    );
                    let _ = req.state.compare_exchange(
                        ReqState::Cancelling as u8,
                        ReqState::Cancelled as u8,
                        Ordering::AcqRel,
                        Ordering::Acquire,
                    );
                } else {
                    // COMPILING -> COMPLETED -> INSTALLED.
                    let completed = req
                        .state
                        .compare_exchange(
                            ReqState::Compiling as u8,
                            ReqState::Completed as u8,
                            Ordering::AcqRel,
                            Ordering::Acquire,
                        )
                        .is_ok();
                    if completed {
                        cache
                            .write()
                            .expect("cache lock")
                            .insert(req.method, req.tier);
                        req.state
                            .store(ReqState::Installed as u8, Ordering::Release);
                    }
                }
                backlog.fetch_sub(1, Ordering::Relaxed);
            }
        }
    }
}

/// Maps an ordinal back to a tier (demotion helper).
// CEP:WHAT Converts an ordinal to a tier.
// CEP:WHY Demotion decrements the ordinal.
// CEP:STATUS complete
// CEP:FAILURE Clamps to T5 for out-of-range values.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-tier
fn tier_from_ordinal(ordinal: u8) -> Tier {
    match ordinal {
        0 => Tier::T0,
        1 => Tier::T1,
        2 => Tier::T2,
        3 => Tier::T3,
        4 => Tier::T4,
        _ => Tier::T5,
    }
}

/// Runs one request's compile loop with interruption points every 100
/// nodes, evaluating the compile deadline at every checkpoint when the
/// request carries a budget (Kernelis 6.7 owned cancellation amendment).
/// The clock is deterministic: one tick advances per checkpoint quantum,
/// so worst-case overshoot is one capped quantum. Returns true when the
/// compile reached COMPLETED (install may proceed); false when it was
/// cancelled or quarantined — a quarantined (expired without
/// install-on-timeout) compile must never install.
// CEP:WHAT Compiles with deadline checkpoints and quarantine ruling.
// CEP:WHY The deadline check lives inside the checkpoint so overshoot
//        is bounded by one quantum; expired compiles are quarantined
//        unless install-on-timeout was opted into.
// CEP:STATUS complete
// CEP:FAILURE False for cancelled or quarantined compiles; the caller
//            transitions the state machine and installs nothing.
// CEP:ASSUMES The budget's tick counter starts at zero per request.
// CEP:COST O(nodes / 100).
// CEP:ID: JIT-z06
// CEP:EVIDENCE cargo test -p vortex-tier
fn compile_with_checkpoints(req: &Request, budget: &mut Option<CompileBudget>) -> bool {
    let mut done = 0usize;
    let mut ticks = 0u64;
    while done < req.nodes {
        if req.cancel.load(Ordering::Acquire) {
            return false;
        }
        done += 100;
        let action = match budget.as_mut() {
            None => CheckpointAction::Continue,
            Some(b) => {
                ticks += b.quantum;
                b.checkpoint(ticks)
            }
        };
        match action {
            CheckpointAction::Continue => {
                // Intentional no-op: the quantum has not
                // expired, so compilation proceeds without
                // state changes.
            }
            CheckpointAction::Quarantine => return false,
            CheckpointAction::ExpiredInstallOnTimeout => {
                // Deadline expired; the host opted into install-on-
                // timeout, so compilation proceeds to install.
            }
        }
    }
    true
}

#[cfg(test)]
mod deadline_tests {
    use super::*;

    // CEP:WHAT An expired deadline quarantines the compile instead of installing it.
    // CEP:WHY The owned extension must fail loudly when its invariant breaks.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier
    #[test]
    fn expired_deadline_quarantines_compile() {
        let c = Controller::new(1);
        c.set_deadline_policy(1, 10, 1, false);
        assert!(c.deadline_enforced());
        let req = c.note_execution(1, 100, 0).expect("hot request");
        assert!(c.wait_done(&req, Duration::from_secs(2)));
        assert_eq!(req.state(), ReqState::Cancelled);
        assert_eq!(c.installed_tier(1), None);
        c.shutdown();
    }

    // CEP:WHAT With the timeout opt-in, an expired compile installs and its outcome is recorded.
    // CEP:WHY The owned extension must fail loudly when its invariant breaks.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier
    #[test]
    fn install_on_timeout_optin_installs_expired_compile() {
        let c = Controller::new(1);
        c.set_deadline_policy(1, 10, 1, true);
        let req = c.note_execution(1, 100, 0).expect("hot request");
        assert!(c.wait_done(&req, Duration::from_secs(2)));
        assert_eq!(req.state(), ReqState::Installed);
        assert_eq!(c.installed_tier(1), Some(Tier::T1));
        c.shutdown();
    }

    // CEP:WHAT Without a deadline policy, compiles install as before.
    // CEP:WHY The owned extension must fail loudly when its invariant breaks.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier
    #[test]
    fn without_policy_compiles_install_as_before() {
        let c = Controller::new(1);
        assert!(!c.deadline_enforced());
        let req = c.note_execution(1, 100, 0).expect("hot request");
        assert!(c.wait_done(&req, Duration::from_secs(2)));
        assert_eq!(req.state(), ReqState::Installed);
        assert_eq!(c.installed_tier(1), Some(Tier::T1));
        c.clear_deadline_policy();
        assert!(!c.deadline_enforced());
        c.shutdown();
    }
}

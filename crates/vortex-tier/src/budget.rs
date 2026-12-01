// CEP:FILE crates/vortex-tier/src/budget.rs
// CEP:WHAT The cancellation deadline amendment: deadline evaluation
//        inside the checkpoint function with a capped quantum, and
//        install-time quarantine for expired compiles unless the host
//        opted into install-on-timeout (Kernelis 6.7).
// CEP:WHY Worst-case overshoot must be one checkpoint quantum and a
//        timed-out compilation must never install silently.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Typed decisions for every checkpoint outcome; the quantum
//        cap is enforced at construction, never silently widened.
// CEP:ASSUMES Deterministic clock: ticks are an explicit counter tests
//        drive; no wall-clock reads.
// CEP:COST O(1) per checkpoint.
// CEP:EVIDENCE cargo test -p vortex-tier --test forcing
//! Cancellation deadline amendment (Kernelis 6.7).

/// The maximum fraction of the budget all checkpoint quanta may consume
/// (Kernelis 6.7: quantum x B_k <= 10% of the budget).
pub const QUANTUM_BUDGET_FRACTION: u64 = 10;

/// Checkpoint outcomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckpointAction {
    /// The deadline holds; compilation continues.
    Continue,
    /// The deadline expired before COMPLETED and the host did not opt
    /// into install-on-timeout: quarantine the compilation.
    Quarantine,
    /// The deadline expired but the host opted into install-on-timeout.
    ExpiredInstallOnTimeout,
}

/// The budget with its deadline and capped checkpoint quantum (Kernelis
/// 6.7 owned cancellation amendment). The clock is an explicit tick
/// counter so tests drive the sequence deterministically.
#[derive(Debug, Clone)]
pub struct CompileBudget {
    /// Total budget in ticks.
    pub budget_ticks: u64,
    /// Capped checkpoint quantum in ticks.
    pub quantum: u64,
    /// Expected checkpoint count used for the cap (B_k).
    pub expected_checkpoints: u64,
    /// Host opt-in: install expired compilations.
    pub install_on_timeout: bool,
    /// Whether the deadline expired before COMPLETED.
    pub expired: bool,
}

impl CompileBudget {
    /// Creates a budget whose quantum is capped so that quantum x
    /// expected_checkpoints stays within 10% of the budget.
    // CEP:WHAT Caps the checkpoint quantum against the budget.
    // CEP:WHY Kernelis 6.7: worst-case overshoot is one capped quantum;
    //        quantum x B_k <= 10% of b_E.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; degenerate inputs clamp to the minimum
    //        quantum of one tick.
    // CEP:ASSUMES budget_ticks and expected_checkpoints are nonzero.
    // CEP:ID: JIT-z03
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier --test forcing
    pub fn new(
        budget_ticks: u64,
        requested_quantum: u64,
        expected_checkpoints: u64,
    ) -> CompileBudget {
        let cps = expected_checkpoints.max(1);
        let cap = (budget_ticks / QUANTUM_BUDGET_FRACTION / cps).max(1);
        CompileBudget {
            budget_ticks: budget_ticks.max(1),
            quantum: requested_quantum.max(1).min(cap),
            expected_checkpoints: cps,
            install_on_timeout: false,
            expired: false,
        }
    }

    /// One interruption checkpoint: evaluates the compile deadline inside
    /// the checkpoint itself (one clock read per checkpoint).
    // CEP:WHAT Evaluates the deadline at an interruption checkpoint.
    // CEP:WHY The deadline check lives inside the checkpoint so overshoot
    //        is bounded by one quantum.
    // CEP:STATUS complete
    // CEP:FAILURE CheckpointAction::Quarantine or ExpiredInstallOnTimeout
    //        once the deadline passes.
    // CEP:ASSUMES now_tick is the monotonic tick counter.
    // CEP:ID: JIT-z04
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier --test forcing
    pub fn checkpoint(&mut self, now_tick: u64) -> CheckpointAction {
        if now_tick > self.budget_ticks {
            self.expired = true;
            if self.install_on_timeout {
                CheckpointAction::ExpiredInstallOnTimeout
            } else {
                CheckpointAction::Quarantine
            }
        } else {
            CheckpointAction::Continue
        }
    }

    /// Whether an expired compilation may install (Kernelis 6.7:
    /// quarantined, not installed, unless install-on-timeout).
    // CEP:WHAT Decides install eligibility for an expired compilation.
    // CEP:WHY Removes the timeout-then-install ambiguity of the
    //        cancellation document's race 1 for embedding contexts.
    // CEP:STATUS complete
    // CEP:FAILURE False for expired compilations without the opt-in.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier --test forcing
    pub fn may_install(&self) -> bool {
        !self.expired || self.install_on_timeout
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantum_is_capped_to_ten_percent_of_budget() {
        // budget 1000, 20 checkpoints: cap = 1000/10/20 = 5 ticks.
        let b = CompileBudget::new(1000, 50, 20);
        assert_eq!(b.quantum, 5);
    }

    #[test]
    fn expired_without_optin_quarantines() {
        let mut b = CompileBudget::new(100, 10, 1);
        assert_eq!(b.checkpoint(90), CheckpointAction::Continue);
        assert_eq!(b.checkpoint(101), CheckpointAction::Quarantine);
        assert!(!b.may_install());
    }

    #[test]
    fn expired_with_optin_installs() {
        let mut b = CompileBudget::new(100, 10, 1);
        b.install_on_timeout = true;
        assert_eq!(b.checkpoint(200), CheckpointAction::ExpiredInstallOnTimeout);
        assert!(b.may_install());
    }
}

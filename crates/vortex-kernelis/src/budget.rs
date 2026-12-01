// CEP:FILE crates/vortex-kernelis/src/budget.rs
// CEP:WHAT Compilation budget: deadline checkpoints, the capped checkpoint
//        quantum, and the quarantine/install-on-timeout arbitration
//        (design 6.7).
// CEP:WHY Budget compliance (invariant 2) and cancellation responsiveness
//        (invariant 6) need one deadline authority: checkpoints read the
//        clock, charge modeled work, and the terminal arbitration decides
//        quarantine versus install for expired compilations.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Checkpoints report Timeout through CheckOutcome; the compile
//        flow turns an expired session into ErrTimeout or an
//        install-on-timeout record.
// CEP:ASSUMES The injected clock returns nanoseconds on one monotonic
//        scale; modeled per-phase costs are constants of this build.
// CEP:COST O(1) per checkpoint; one clock read per checkpoint.
// CEP:EVIDENCE cargo test -p vortex-kernelis
//! Compilation budget, deadline checkpoints, and install arbitration.
//!
//! The budget is the contract, not a fixed latency claim: a compilation
//! that finishes inside its deadline installs normally, one that expires
//! is quarantined (never installed silently) unless the host opted into
//! install-on-timeout. Deadline checks happen inside the checkpoints
//! themselves, so the worst-case overshoot is one checkpoint interval.

use std::sync::Arc;
use std::time::Instant;

/// Outcome of one budget or cancel checkpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckOutcome {
    /// The session is inside its budget and no cancel was observed.
    OnBudget,
    /// The deadline has expired; the compile flow keeps going and
    /// arbitrates quarantine versus install at completion (design 6.7).
    Timeout,
    /// The host cancel flag was observed; the session aborts with
    /// `VORTEX_ERR_CANCELLED` at the next checkpoint.
    Cancelled,
}

/// Shared clock: nanoseconds on one monotonic scale.
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// The checkpoint quantum divisor: the quantum is capped at one tenth of
/// the budget, so modeled work between clock reads stays within ten
/// percent of the budget (design 6.7 quantum cap).
pub const QUANTUM_DIVISOR: u64 = 10;

/// Modeled planning cost per UGB code byte. The T1 cost model budgets
/// about ten microseconds for a typical two-hundred-byte function.
pub const MODEL_NS_PER_BYTE: u64 = 50;

/// Modeled cost of the unit verification phase.
pub const VERIFY_PHASE_NS: u64 = 5_000;

/// Modeled cost of the allocation-effect scan phase.
pub const SCAN_PHASE_NS: u64 = 5_000;

/// The capped checkpoint quantum for one budget.
// CEP:WHAT Computes the checkpoint quantum for a budget.
// CEP:WHY Design 6.7: quantum times work per checkpoint stays within ten
//        percent of the budget; the cap is one pure function.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; sub-quantum budgets clamp to one nanosecond.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-kernelis
pub fn quantum_ns(budget_ns: u64) -> u64 {
    (budget_ns / QUANTUM_DIVISOR).max(1)
}

/// The system monotonic clock as a `Clock`.
// CEP:WHAT Builds the default monotonic nanosecond clock.
// CEP:WHY The registry needs one wall-clock source for real compiles.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Instant is monotonic on the host platform.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-kernelis
pub fn system_clock() -> Clock {
    let start = Instant::now();
    Arc::new(move || start.elapsed().as_nanos() as u64)
}

/// The wall-clock budget of one compilation session (design 6.7).
///
/// The deadline is fixed at construction: deadline equals the first clock
/// read plus the budget. Checkpoints charge modeled work and read the
/// clock once each; an expired session keeps compiling and is arbitrated
/// at completion (quarantine or install-on-timeout).
pub struct Budget {
    budget_ns: u64,
    deadline: u64,
    spent: u64,
    since_read: u64,
    expired: bool,
    clock: Clock,
}

impl Budget {
    /// Opens a budget session against one clock.
    // CEP:WHAT Creates a budget with its deadline from the clock.
    // CEP:WHY One deadline per session keeps every checkpoint consistent.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The clock is monotonic.
    // CEP:COST O(1); one clock read.
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn new(budget_ns: u64, clock: Clock) -> Budget {
        let now = clock();
        Budget {
            budget_ns,
            deadline: now.saturating_add(budget_ns),
            spent: 0,
            since_read: 0,
            expired: false,
            clock,
        }
    }

    /// One deadline checkpoint: charges modeled work and reads the clock
    /// once (design 6.7: the deadline check lives inside the checkpoint).
    // CEP:WHAT Charges modeled work and evaluates the deadline.
    // CEP:WHY Invariant 2: budget compliance is observed at checkpoints;
    //        expiry is recorded here and arbitrated at session completion.
    // CEP:STATUS complete
    // CEP:FAILURE CheckOutcome::Timeout once the deadline has passed.
    // CEP:ASSUMES modeled_ns is a modeled cost, not a measured one.
    // CEP:COST O(1); one clock read per checkpoint.
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    // CEP:ID: KERNELIS-a07
    pub fn checkpoint(&mut self, modeled_ns: u64) -> CheckOutcome {
        self.spent = self.spent.saturating_add(modeled_ns);
        self.since_read = self.since_read.saturating_add(modeled_ns);
        let now = (self.clock)();
        if now >= self.deadline {
            self.expired = true;
        }
        if self.expired {
            CheckOutcome::Timeout
        } else {
            CheckOutcome::OnBudget
        }
    }

    /// The combined interruption checkpoint: cancel flag first, then the
    /// deadline. This is the checkpoint the compile loop polls.
    // CEP:WHAT Evaluates cancel and deadline for one checkpoint interval.
    // CEP:WHY Invariant 6: a set cancel flag is observed within one
    //        checkpoint interval; budget expiry is recorded, not fatal.
    // CEP:STATUS complete
    // CEP:FAILURE CheckOutcome::Cancelled aborts the session.
    // CEP:ASSUMES None.
    // CEP:COST O(1); one clock read.
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    // CEP:ID: KERNELIS-a08
    pub fn session_check(&mut self, cancelled: bool) -> CheckOutcome {
        if cancelled {
            return CheckOutcome::Cancelled;
        }
        self.checkpoint(0)
    }

    /// Whether the deadline has expired (one clock read).
    // CEP:WHAT Reports and records deadline expiry at completion time.
    // CEP:WHY Design 6.7: the arbitration at COMPLETED needs one final
    //        deadline evaluation.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1); one clock read.
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn expired(&mut self) -> bool {
        let now = (self.clock)();
        if now >= self.deadline {
            self.expired = true;
        }
        self.expired
    }

    /// Modeled work charged so far, in nanoseconds.
    // CEP:WHAT Reports the modeled spend.
    // CEP:WHY Diagnostics carry the modeled cost as the aux payload.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn spent_ns(&self) -> u64 {
        self.spent
    }

    /// Modeled work accumulated since the last clock read; exceeding the
    /// quantum means the next checkpoint interval overshot its cap.
    // CEP:WHAT Reports the modeled work since the last clock read.
    // CEP:WHY The quantum cap (design 6.7) bounds overshoot per interval.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn since_read_ns(&self) -> u64 {
        self.since_read
    }

    /// The configured budget in nanoseconds.
    // CEP:WHAT Reports the configured budget.
    // CEP:WHY Diagnostics and tests read the budget back.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn budget_ns(&self) -> u64 {
        self.budget_ns
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::Status::ErrCancelled as CANCELLED_SENTINEL_UNUSED;
    use std::sync::Mutex;

    /// Checkpoints stay on budget until the fake clock crosses the
    /// deadline, then report timeout at every later checkpoint.
    // CEP:WHAT Tests the deadline checkpoint transition.
    // CEP:WHY Invariant 2: expiry must be observed at checkpoints and stay
    //        observed for the rest of the session.
    // CEP:STATUS complete
    // CEP:FAILURE Assertion failure only.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    // CEP:ID: KERNELIS-a48
    #[test]
    fn deadline_checkpoints_flip_on_fake_clock() {
        let t = Arc::new(Mutex::new(1_000u64));
        let t2 = Arc::clone(&t);
        let clock: Clock = Arc::new(move || *t2.lock().unwrap());
        let mut b = Budget::new(1_000, clock);
        assert_eq!(b.checkpoint(600), CheckOutcome::OnBudget);
        *t.lock().unwrap() = 1_500;
        assert_eq!(b.checkpoint(600), CheckOutcome::OnBudget);
        *t.lock().unwrap() = 2_000;
        assert_eq!(b.checkpoint(100), CheckOutcome::Timeout);
        assert_eq!(b.checkpoint(0), CheckOutcome::Timeout);
        assert!(b.expired());
        assert_eq!(b.spent_ns(), 1_300);
    }

    /// The cancel flag aborts at the combined checkpoint before the
    /// deadline is even consulted.
    // CEP:WHAT Tests the combined cancel-plus-deadline checkpoint.
    // CEP:WHY Invariant 6: cancel is observed within one checkpoint.
    // CEP:STATUS complete
    // CEP:FAILURE Assertion failure only.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    #[test]
    fn session_check_reports_cancel_first() {
        let clock: Clock = Arc::new(|| 0);
        let mut b = Budget::new(10, clock);
        assert_eq!(b.session_check(false), CheckOutcome::OnBudget);
        assert_eq!(b.session_check(true), CheckOutcome::Cancelled);
        let _ = CANCELLED_SENTINEL_UNUSED;
    }

    /// The quantum is capped at one tenth of the budget and never zero.
    // CEP:WHAT Tests the quantum cap.
    // CEP:WHY Design 6.7 caps the checkpoint quantum at ten percent.
    // CEP:STATUS complete
    // CEP:FAILURE Assertion failure only.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    #[test]
    fn quantum_is_capped_fraction_of_budget() {
        assert_eq!(quantum_ns(1_000_000), 100_000);
        assert_eq!(quantum_ns(0), 1);
        let clock: Clock = Arc::new(|| 0);
        let b = Budget::new(1_000_000, clock);
        assert_eq!(b.since_read_ns(), 0);
        assert_eq!(b.budget_ns(), 1_000_000);
    }
}

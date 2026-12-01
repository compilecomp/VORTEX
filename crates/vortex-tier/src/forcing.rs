// CEP:FILE crates/vortex-tier/src/forcing.rs
// CEP:WHAT Tier-transition forcing hooks: explicit external-trigger
//        force-promote and force-demote entry points with sealed-mode
//        threshold freezing and TA-mode guards (Chronon 6.6 owned tier
//        extensions; Dualis 6.6 TA integration).
// CEP:WHY Bit-Exact replay installs and deopts at recorded points; TA
//        functions promote stepwise and never demote for budget reasons.
//        The hooks are the tiered system's external-trigger plumbing.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Typed ForcingError values for every guard violation; a
//        refused force never mutates controller state.
// CEP:ASSUMES Deterministic model: the caller drives replay sequences.
// CEP:COST O(1) per force; O(1) per seal check.
// CEP:EVIDENCE cargo test -p vortex-tier --test forcing
//! Tier-transition forcing hooks (Chronon 6.6; Dualis 6.6).

use crate::budget::CompileBudget;
use crate::controller::{Controller, QueueEntry, ReqState, Request, Tier};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Arc;

/// Forcing-hook failures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForcingError {
    /// The target tier is not the next step of the ladder and the
    /// controller is not sealed (stepwise ladder guard).
    NotStepwise,
    /// The target tier is not below the current tier (demotion guard).
    NotDemotion,
    /// The function is in TA mode and the demotion reason is budget;
    /// TA code never demotes for budget reasons (Dualis 6.6).
    BudgetDemotionRefused,
    /// The function holds no controller state yet.
    UnknownFunction,
}

impl Controller {
    /// Enters sealed recording mode (Chronon 6.6): threshold-driven
    /// promotion is disabled while sealed — Bit-Exact replay installs,
    /// deopts, and moves at the recorded points through the forcing
    /// hooks, so recorded runs lose adaptivity, never reproducibility.
    // CEP:WHAT Freezes adaptive thresholds via the inner seal flag.
    // CEP:WHY note_execution consults the flag and defers promotion
    //        decisions to the forcing hooks while sealed.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier --test forcing
    pub fn seal(&self) {
        self.inner.lock().expect("controller lock").sealed = true;
    }

    /// Leaves sealed mode.
    // CEP:WHAT Unfreezes adaptive thresholds.
    // CEP:WHY Only opt-in recorded runs lose adaptivity.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier --test forcing
    pub fn unseal(&self) {
        self.inner.lock().expect("controller lock").sealed = false;
    }

    /// Whether sealed mode is active.
    // CEP:WHAT Reports the seal flag.
    // CEP:WHY Replay harnesses assert the frozen policy.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier --test forcing
    pub fn is_sealed(&self) -> bool {
        self.inner.lock().expect("controller lock").sealed
    }

    /// Marks a function as an AOT/TA-mode function holding a logical
    /// tier of T1-equivalent with a provenance-tagged external profile
    /// (Dualis 6.6); TA functions skip budget demotion.
    // CEP:WHAT Installs TA-mode logical tier for a function.
    // CEP:WHY TA is a mode, not a seventh tier; the logical tier keeps
    //        thresholds and monotonicity unchanged.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier --test forcing
    pub fn install_ta_logical(&self, method: u32) {
        let mut inner = self.inner.lock().expect("controller lock");
        let fs = inner
            .functions
            .entry(method)
            .or_insert(crate::controller::FunctionState {
                tier: Tier::T1,
                invocations: 0,
                loop_iterations: 0,
                deopts: 0,
            });
        fs.tier = Tier::T1;
        inner.ta_methods.insert(method);
    }

    /// Whether a function runs in TA mode.
    // CEP:WHAT Reports TA-mode membership.
    // CEP:WHY The demotion guard consults it.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier --test forcing
    pub fn is_ta(&self, method: u32) -> bool {
        self.inner
            .lock()
            .expect("controller lock")
            .ta_methods
            .contains(&method)
    }

    /// External-trigger install entry point (Chronon 6.6): promotes a
    /// method one step of the ladder and enqueues the compile request.
    /// Outside sealed mode the promotion must be stepwise; sealed replay
    /// may force the exact recorded transition, including skips.
    // CEP:WHAT Forces a promotion from an external trigger.
    // CEP:WHY Bit-Exact replay installs at the recorded points through
    //        this hook; guards preserve the stepwise ladder otherwise.
    // CEP:STATUS complete
    // CEP:FAILURE ForcingError::NotStepwise for unsealed skips;
    //            ForcingError::UnknownFunction for untracked methods.
    // CEP:ASSUMES The caller serializes concurrent forces per method.
    // CEP:ID: JIT-z01
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier --test forcing
    pub fn force_promote(&self, method: u32, to: Tier) -> Result<Request, ForcingError> {
        let (hotness, seq, id, budget) = {
            let mut inner = self.inner.lock().expect("controller lock");
            let sealed = inner.sealed;
            let fs = inner
                .functions
                .get_mut(&method)
                .ok_or(ForcingError::UnknownFunction)?;
            let current = fs.tier;
            if to <= current {
                return Err(ForcingError::NotDemotion);
            }
            if !sealed && current.next() != Some(to) {
                return Err(ForcingError::NotStepwise);
            }
            fs.tier = to;
            let hotness = fs.invocations + 10 * fs.loop_iterations;
            let id = inner.next_id;
            inner.next_id += 1;
            inner.seq += 1;
            let budget = inner.deadline.as_ref().map(|p| {
                let mut b =
                    CompileBudget::new(p.budget_ticks, p.requested_quantum, p.expected_checkpoints);
                b.install_on_timeout = p.install_on_timeout;
                b
            });
            (hotness, inner.seq, id, budget)
        };
        let request = Request {
            id,
            method,
            tier: to,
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
        Ok(request)
    }

    /// External-trigger deopt entry point (Chronon 6.6): demotes a
    /// method to a strictly lower tier and drops its installed code.
    /// Budget-driven demotion is refused for TA functions (Dualis 6.6).
    // CEP:WHAT Forces a demotion from an external trigger.
    // CEP:WHY Replay deopts at recorded points; TA monotonicity forbids
    //        budget demotion for TA functions.
    // CEP:STATUS complete
    // CEP:FAILURE ForcingError::NotDemotion for upward targets;
    //            ForcingError::BudgetDemotionRefused for TA functions.
    // CEP:ASSUMES None.
    // CEP:ID: JIT-z02
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier --test forcing
    pub fn force_demote(
        &self,
        method: u32,
        to: Tier,
        budget_reason: bool,
    ) -> Result<(), ForcingError> {
        {
            let mut inner = self.inner.lock().expect("controller lock");
            if inner.ta_methods.contains(&method) && budget_reason {
                return Err(ForcingError::BudgetDemotionRefused);
            }
            let fs = inner
                .functions
                .get_mut(&method)
                .ok_or(ForcingError::UnknownFunction)?;
            if to >= fs.tier {
                return Err(ForcingError::NotDemotion);
            }
            fs.tier = to;
        }
        self.cache.write().expect("cache lock").remove(&method);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // CEP:WHAT Force-promote requires stepwise tiers unless the world is sealed.
    // CEP:WHY The owned extension must fail loudly when its invariant breaks.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier
    #[test]
    fn force_promote_requires_stepwise_unless_sealed() {
        let c = Controller::new(1);
        c.note_execution(1, 0, 0);
        assert_eq!(
            c.force_promote(1, Tier::T3).map(|_| ()),
            Err(ForcingError::NotStepwise)
        );
        c.seal();
        assert!(c.force_promote(1, Tier::T3).is_ok());
        c.unseal();
        c.shutdown();
    }

    // CEP:WHAT Force-demote refuses guarded targets and TA budget reasons.
    // CEP:WHY The owned extension must fail loudly when its invariant breaks.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier
    #[test]
    fn force_demote_guards_and_ta_budget_refusal() {
        let c = Controller::new(1);
        c.note_execution(1, 0, 0);
        assert_eq!(
            c.force_demote(1, Tier::T5, false),
            Err(ForcingError::NotDemotion)
        );
        c.install_ta_logical(1);
        assert!(c.is_ta(1));
        assert_eq!(
            c.force_demote(1, Tier::T0, true),
            Err(ForcingError::BudgetDemotionRefused)
        );
        assert_eq!(c.force_demote(1, Tier::T0, false), Ok(()));
        assert_eq!(c.tier_of(1), Tier::T0);
        c.shutdown();
    }

    // CEP:WHAT Sealed mode freezes the adaptive thresholds.
    // CEP:WHY The owned extension must fail loudly when its invariant breaks.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-tier
    #[test]
    fn sealed_mode_freezes_adaptive_thresholds() {
        let c = Controller::new(1);
        c.note_execution(1, 1000, 0);
        c.seal();
        c.note_execution(1, 1, 0);
        assert_eq!(c.tier_of(1), Tier::T1);
        c.shutdown();
    }
}

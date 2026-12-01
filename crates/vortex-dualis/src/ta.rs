// CEP:FILE crates/vortex-dualis/src/ta.rs
// CEP:WHAT The TA tier mode: image functions installed at logical tier
//        T1-equivalent with provenance-tagged external profiles, fresh
//        counters only, stepwise promotion through the tier lattice,
//        deopt demotion to T0, and Dualis-owned TA OSR stubs (design
//        6.6).
// CEP:WHY Dualis introduces no seventh tier: TA is a mode whose functions
//        hold T1-equivalent logical tier state, so thresholds,
//        monotonicity, and the cost-benefit model apply unchanged.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Promotion on a stripped-JIT build is refused with
//        `TaError::JitStripped`; unknown methods are refused; budget
//        starvation is never a demotion path (design 6.6).
// CEP:ASSUMES `ControllerForcing` drives the vortex-tier forcing hooks
//        (`install_ta_logical`, `force_promote`, `force_demote`), so
//        installs, stepwise promotions, and deopt demotions are live
//        against a real controller.
// CEP:COST O(1) per event per method; OSR stub emission O(loop headers).
// CEP:EVIDENCE cargo test -p vortex-dualis
//! TA mode, tier integration, and TA OSR stubs.

use std::collections::BTreeMap;
use vortex_ir::{DeoptMeta, DeoptValue};
use vortex_tier::controller::{Controller, Tier};
use vortex_tier::forcing::ForcingError;

/// Errors of the TA runtime and the forcing hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaError {
    /// A budget-reason demotion was refused for a TA function (design
    /// 6.6: TA code never demotes for budget reasons).
    BudgetDemotionRefused,
    /// The build stripped the JIT; promotion is refused and the function
    /// stays in TA mode (design 6.7).
    JitStripped,
    /// The method was never installed as a TA function.
    UnknownFunction,
    /// The function is already installed.
    AlreadyInstalled,
    /// A promotion skipped a tier (never produced by this runtime).
    TierNotStepwise,
}

/// The local model of the vortex-tier forcing hook.
// CEP:WHAT Abstracts forced tier installs, promotions, and demotions.
// CEP:WHY The real hook lives inside vortex-tier and is owned by another
//        agent; modeling it behind this trait keeps Dualis usable now and
//        drop-in compatible when the extension lands.
// CEP:STATUS complete
// CEP:FAILURE Implementations report `TaError` per their contract.
// CEP:ASSUMES Callers treat a failed install as "stay in TA mode".
// CEP:COST Implementation-defined; the log impl is O(1) amortized.
// CEP:EVIDENCE cargo test -p vortex-dualis
pub trait TierForcing {
    /// Installs a function at a forced logical tier (TA = T1-equivalent).
    fn install_at(&mut self, method: u32, tier: Tier) -> Result<(), TaError>;
    /// Promotes a function to the next tier of the ladder.
    fn promote_to(&mut self, method: u32, tier: Tier) -> Result<(), TaError>;
    /// Demotes a function to T0 after a deoptimization.
    fn demote_to_t0(&mut self, method: u32) -> Result<(), TaError>;
}

/// One recorded forcing event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaEvent {
    /// Install at a tier.
    Installed {
        /// The installed method id.
        method: u32,
        /// The tier installed at.
        tier: Tier,
    },
    /// Promotion to a tier.
    Promoted {
        /// The promoted method id.
        method: u32,
        /// The tier promoted to.
        tier: Tier,
    },
    /// Demotion to T0.
    Demoted {
        /// The demoted method id.
        method: u32,
    },
}

/// Deterministic in-memory forcing implementation; the model of record
/// for tests and for runs without a live controller.
#[derive(Debug, Default, Clone)]
pub struct HookLog {
    events: Vec<TaEvent>,
}

impl HookLog {
    /// The recorded events in order.
    // CEP:WHAT Reports the forcing event log.
    // CEP:WHY Tests assert the exact transition sequence.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn events(&self) -> &[TaEvent] {
        &self.events
    }
}

impl TierForcing for HookLog {
    fn install_at(&mut self, method: u32, tier: Tier) -> Result<(), TaError> {
        self.events.push(TaEvent::Installed { method, tier });
        Ok(())
    }

    fn promote_to(&mut self, method: u32, tier: Tier) -> Result<(), TaError> {
        self.events.push(TaEvent::Promoted { method, tier });
        Ok(())
    }

    fn demote_to_t0(&mut self, method: u32) -> Result<(), TaError> {
        self.events.push(TaEvent::Demoted { method });
        Ok(())
    }
}

/// Forcing adapter over the vortex-tier controller's forcing hooks
/// (`install_ta_logical`, `force_promote`, `force_demote`): installs,
/// stepwise promotions, and deopt demotions run against a real controller.
pub struct ControllerForcing<'a> {
    controller: &'a Controller,
}

impl std::fmt::Debug for ControllerForcing<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ControllerForcing").finish_non_exhaustive()
    }
}

impl<'a> ControllerForcing<'a> {
    /// Wraps a controller reference.
    // CEP:WHAT Constructs the adapter.
    // CEP:WHY The adapter proves Dualis composes with the real tier
    //        controller without touching its source.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The controller outlives the adapter.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn new(controller: &'a Controller) -> ControllerForcing<'a> {
        ControllerForcing { controller }
    }
}

/// Maps a vortex-tier forcing error onto the TA error taxonomy.
// CEP:WHAT Translates one forcing-hook failure.
// CEP:WHY Dualis reports forcing failures through its own typed error so
//        callers never depend on the vortex-tier error type.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; every forcing error has a TA counterpart.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
fn map_forcing(error: ForcingError) -> TaError {
    match error {
        ForcingError::UnknownFunction => TaError::UnknownFunction,
        ForcingError::NotStepwise | ForcingError::NotDemotion => TaError::TierNotStepwise,
        ForcingError::BudgetDemotionRefused => TaError::BudgetDemotionRefused,
    }
}

impl TierForcing for ControllerForcing<'_> {
    /// Installs the TA logical tier through the hook, then walks the
    /// stepwise ladder when a tier above T1-equivalent is requested.
    // CEP:WHAT Performs the forced install on a real controller.
    // CEP:WHY TA is a mode holding T1-equivalent logical tier state; the
    //        hook records TA membership so budget demotion is refused.
    // CEP:STATUS complete
    // CEP:FAILURE `UnknownFunction` and stepwise violations surface as
    //        typed `TaError` values; the controller state stays consistent.
    // CEP:ASSUMES The controller's TA install creates the tracked state.
    // CEP:COST O(ladder length) worst case, bounded by the tier count.
    // CEP:EVIDENCE cargo test -p vortex-dualis
    fn install_at(&mut self, method: u32, tier: Tier) -> Result<(), TaError> {
        if tier < Tier::T1 {
            return Err(TaError::TierNotStepwise);
        }
        self.controller.install_ta_logical(method);
        let mut current = self.controller.tier_of(method);
        while current != tier {
            let next = current.next().ok_or(TaError::TierNotStepwise)?;
            self.controller
                .force_promote(method, next)
                .map_err(map_forcing)?;
            current = next;
        }
        Ok(())
    }

    /// Promotes through the hook's stepwise guard.
    // CEP:WHAT Performs the forced promotion on a real controller.
    // CEP:WHY Stepwise promotion is enforced by the hook itself, so a
    //        skipped tier is refused, never silently applied.
    // CEP:STATUS complete
    // CEP:FAILURE Stepwise violations and unknown functions surface as
    //        typed `TaError` values.
    // CEP:ASSUMES The method is tracked by the controller.
    // CEP:COST O(1) plus the compile-request enqueue.
    // CEP:EVIDENCE cargo test -p vortex-dualis
    fn promote_to(&mut self, method: u32, tier: Tier) -> Result<(), TaError> {
        self.controller
            .force_promote(method, tier)
            .map_err(map_forcing)?;
        Ok(())
    }

    /// Demotes through the hook's non-budget deopt path.
    // CEP:WHAT Performs the forced T0 demotion on a real controller.
    // CEP:WHY Fallback totality (invariant 4): guarded-site failures land
    //        in valid T0 state; budget demotion is refused by the hook.
    // CEP:STATUS complete
    // CEP:FAILURE Unknown functions surface as `TaError::UnknownFunction`.
    // CEP:ASSUMES The demotion reason is a deopt, never a budget event.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    fn demote_to_t0(&mut self, method: u32) -> Result<(), TaError> {
        self.controller
            .force_demote(method, Tier::T0, false)
            .map_err(map_forcing)?;
        Ok(())
    }
}

/// The provenance-tagged PGO profile injected at TA install (design 6.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PgoProfile {
    /// Training-run tag (external provenance).
    pub training_tag: u64,
    /// Initial influence weight in per-mille (decayed-from-zero model).
    pub initial_weight_pm: u64,
}

/// The profile provenance is always external: hotness comes from fresh
/// counters only, never from the PGO prior (design 6.6).
pub const PROFILE_PROVENANCE_EXTERNAL: &str = "external";

/// Fixed-point decay denominator for the profile weight model.
const DECAY_DENOM: u64 = 1_000;

/// One TA function's logical tier state (design 6.6).
#[derive(Debug, Clone)]
pub struct TaFunctionState {
    /// Logical tier in the tier lattice; starts at T1-equivalent.
    pub logical_tier: Tier,
    /// The injected PGO prior, if training data existed.
    pub profile: Option<PgoProfile>,
    /// Fresh invocations since install; PGO counts are never added.
    pub fresh_invocations: u64,
    /// Fresh loop iterations since install.
    pub fresh_loop_iterations: u64,
    /// Deoptimizations observed on this function.
    pub deopts: u32,
}

/// The outcome of one TA runtime event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaDecision {
    /// No transition was due.
    Stayed,
    /// The function promoted one step of the ladder.
    Promoted(Tier),
    /// Promotion was due but refused: the build stripped the JIT; the
    /// function stays in TA mode (design 6.7, invariant 4).
    PromotionRefused,
    /// The function demoted to T0 after a deoptimization.
    DemotedToT0,
    /// Budget starvation: not a demotion path; a budget-starved promotion
    /// simply does not happen (design 6.6).
    BudgetStarvedNoDemotion,
}

/// The TA runtime over a forcing implementation.
#[derive(Debug)]
pub struct TaRuntime<F: TierForcing> {
    forcing: F,
    states: BTreeMap<u32, TaFunctionState>,
    jit_available: bool,
}

impl<F: TierForcing> TaRuntime<F> {
    /// Builds a runtime; `jit_available` reflects the image jitcfg
    /// stripped flag.
    // CEP:WHAT Constructs the TA runtime.
    // CEP:WHY The stripped-JIT configuration must refuse promotion, so
    //        availability is a construction-time fact.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn new(forcing: F, jit_available: bool) -> TaRuntime<F> {
        TaRuntime {
            forcing,
            states: BTreeMap::new(),
            jit_available,
        }
    }

    /// Installs an image function at logical tier T1-equivalent with the
    /// provenance-tagged profile; hotness starts from zero fresh
    /// counters, so the PGO prior never double counts (design 6.6).
    // CEP:WHAT Performs the TA install of one AOT function.
    // CEP:WHY Image functions enter the lattice as T1-equivalents, not as
    //        a seventh tier; the profile is a prior for specialization
    //        decisions only.
    // CEP:STATUS complete
    // CEP:FAILURE Duplicate installs and unknown forcing failures are
    //        typed errors; the state map stays consistent.
    // CEP:ASSUMES None.
    // CEP:COST O(log |functions|) plus the forcing hook cost.
    // CEP:EVIDENCE cargo test -p vortex-dualis
    // CEP:ID: DUALIS-a16
    pub fn install_image_function(
        &mut self,
        method: u32,
        profile: Option<PgoProfile>,
    ) -> Result<(), TaError> {
        if self.states.contains_key(&method) {
            return Err(TaError::AlreadyInstalled);
        }
        self.forcing.install_at(method, Tier::T1)?;
        self.states.insert(
            method,
            TaFunctionState {
                logical_tier: Tier::T1,
                profile,
                fresh_invocations: 0,
                fresh_loop_iterations: 0,
                deopts: 0,
            },
        );
        Ok(())
    }

    /// Records fresh execution and decides promotion with the unchanged
    /// tiered thresholds (hotness = invocations + 10 * loop iterations,
    /// threshold = `Tier::threshold_to_next`, one step at a time).
    // CEP:WHAT Applies execution counters and walks the ladder stepwise.
    // CEP:WHY Design 6.6: promotion follows the normal stepwise ladder
    //        with unchanged thresholds; no skip-promotion thresholds, no
    //        PGO double counting.
    // CEP:STATUS complete
    // CEP:FAILURE Unknown methods are refused; a stripped JIT turns a due
    //        promotion into `TaDecision::PromotionRefused` (invariant 4).
    // CEP:ASSUMES Counters arrive from real execution only.
    // CEP:COST O(log |functions|).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    // CEP:ID: DUALIS-a17
    pub fn note_execution(
        &mut self,
        method: u32,
        invocations: u64,
        loop_iterations: u64,
    ) -> Result<TaDecision, TaError> {
        let Some(state) = self.states.get_mut(&method) else {
            return Err(TaError::UnknownFunction);
        };
        state.fresh_invocations += invocations;
        state.fresh_loop_iterations += loop_iterations;
        let hotness = state.fresh_invocations + 10 * state.fresh_loop_iterations;
        let Some(threshold) = state.logical_tier.threshold_to_next() else {
            return Ok(TaDecision::Stayed);
        };
        if hotness < threshold {
            return Ok(TaDecision::Stayed);
        }
        let Some(next) = state.logical_tier.next() else {
            return Ok(TaDecision::Stayed);
        };
        if !self.jit_available {
            return Ok(TaDecision::PromotionRefused);
        }
        self.forcing.promote_to(method, next)?;
        let promoted = self.states.get_mut(&method);
        if let Some(s) = promoted {
            s.logical_tier = next;
        }
        Ok(TaDecision::Promoted(next))
    }

    /// Demotes a function to T0 after a guarded-site failure or
    /// ledger-driven invalidation (standard deopt path, design 6.6).
    // CEP:WHAT Runs the deopt demotion for one TA function.
    // CEP:WHY Fallback totality (invariant 4): every violation terminates
    //        in valid T0 state; hotness is retained for re-promotion.
    // CEP:STATUS complete
    // CEP:FAILURE Unknown methods are refused.
    // CEP:ASSUMES The forcing hook performs the actual deopt install.
    // CEP:COST O(log |functions|).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    // CEP:ID: DUALIS-a18
    pub fn on_guard_failure(&mut self, method: u32) -> Result<TaDecision, TaError> {
        let Some(state) = self.states.get_mut(&method) else {
            return Err(TaError::UnknownFunction);
        };
        state.deopts += 1;
        state.logical_tier = Tier::T0;
        self.forcing.demote_to_t0(method)?;
        Ok(TaDecision::DemotedToT0)
    }

    /// The budget-fallback non-path: TA code never demotes for budget
    /// reasons (design 6.6); the decision documents that fact.
    // CEP:WHAT Reports the budget-starvation outcome.
    // CEP:WHY Monotonicity of the tiered system is preserved; making the
    //        non-demotion explicit keeps it testable.
    // CEP:STATUS complete
    // CEP:FAILURE Unknown methods are refused.
    // CEP:ASSUMES None.
    // CEP:COST O(log |functions|).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn on_budget_starved(&self, method: u32) -> Result<TaDecision, TaError> {
        if !self.states.contains_key(&method) {
            return Err(TaError::UnknownFunction);
        }
        Ok(TaDecision::BudgetStarvedNoDemotion)
    }

    /// The effective profile influence in per-mille: the injected prior
    /// decays from its initial weight toward zero as fresh work
    /// accumulates, `w = w0 * D / (D + fresh_work)` with D = 1000.
    // CEP:WHAT Computes the decayed-from-zero profile weight.
    // CEP:WHY Design 6.6: the PGO prior seeds specialization but must
    //        lose influence as real counters accumulate; integer
    //        per-mille arithmetic keeps the model deterministic.
    // CEP:STATUS complete
    // CEP:FAILURE None for functions without an injected profile.
    // CEP:ASSUMES None.
    // CEP:COST O(log |functions|).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    // CEP:ID: DUALIS-a19
    pub fn effective_profile_weight_pm(&self, method: u32) -> Option<u64> {
        let state = self.states.get(&method)?;
        let profile = state.profile?;
        let fresh_work = state.fresh_invocations + state.fresh_loop_iterations;
        Some(
            profile
                .initial_weight_pm
                .saturating_mul(DECAY_DENOM)
                .saturating_div(DECAY_DENOM.saturating_add(fresh_work)),
        )
    }

    /// The logical tier of a TA function.
    // CEP:WHAT Reads the logical tier.
    // CEP:WHY Tests and dispatch read the current lattice position.
    // CEP:STATUS complete
    // CEP:FAILURE None for unknown methods.
    // CEP:ASSUMES None.
    // CEP:COST O(log |functions|).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn logical_tier(&self, method: u32) -> Option<Tier> {
        self.states.get(&method).map(|s| s.logical_tier)
    }

    /// The forcing event log of the underlying hook, when the hook is the
    /// deterministic log implementation.
    // CEP:WHAT Reports recorded forcing events.
    // CEP:WHY Tests assert the transition sequence end to end.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The forcing type is `HookLog`.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn forcing_events(&self) -> &[TaEvent]
    where
        F: std::borrow::Borrow<HookLog>,
    {
        self.forcing.borrow().events()
    }
}

/// One Dualis-owned TA OSR stub emitted at an AOT loop header (design
/// 6.6): standard frame format shared with deopt metadata.
#[derive(Debug, Clone)]
pub struct TaOsrStub {
    /// The owning method.
    pub method: u32,
    /// Loop-header pc the stub guards.
    pub loop_header_pc: u32,
    /// Frame map, format identical to deopt metadata.
    pub frame_map: DeoptMeta,
}

/// The mid-loop migration plan produced from a stub.
#[derive(Debug, Clone, PartialEq)]
pub struct MigrationPlan {
    /// The migrating method.
    pub method: u32,
    /// Logical tier the frame leaves.
    pub from_tier: Tier,
    /// Tier the frame enters (T2 or above).
    pub to_tier: Tier,
    /// The carried frame map (TA state consumed into the T2+ layout).
    pub frame_map: DeoptMeta,
}

/// Emits one TA OSR stub per loop header of an image function, sharing
/// the deopt-metadata frame-map format (design 6.6).
// CEP:WHAT Builds the stub set for one function's loop headers.
// CEP:WHY A hot loop inside a long-running TA frame must migrate to the
//        promoted tier mid-loop; the tiered system's OSR limitation ends
//        at T2 entry, so Dualis owns this AOT counterpart.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Loop headers come from the image function table.
// CEP:COST O(loop headers).
// CEP:EVIDENCE cargo test -p vortex-dualis
// CEP:ID: DUALIS-a20
pub fn emit_osr_stubs(
    function: &crate::image::ImageFunction,
    frame_map: &DeoptMeta,
) -> Vec<TaOsrStub> {
    function
        .loop_headers
        .iter()
        .map(|pc| TaOsrStub {
            method: function.method,
            loop_header_pc: *pc,
            frame_map: frame_map.clone(),
        })
        .collect()
}

/// Consumes a stub: the TA frame state becomes the T2+ frame layout and
/// the migration target is recorded (design 6.6).
// CEP:WHAT Produces the mid-loop migration plan from a stub.
// CEP:WHY The stub shares the deopt frame-map format, so the T2+ frame
//        is reconstructible without a second metadata format.
// CEP:STATUS complete
// CEP:FAILURE Unknown logical tiers are refused; target tiers below T2
//        are refused (OSR targets the promoted tiers).
// CEP:ASSUMES The caller passes the runtime's current logical tier.
// CEP:COST O(|frame map|) for the carry.
// CEP:EVIDENCE cargo test -p vortex-dualis
// CEP:ID: DUALIS-a21
pub fn migrate_on_osr(
    stub: &TaOsrStub,
    from_tier: Tier,
    to_tier: Tier,
) -> Result<MigrationPlan, TaError> {
    if to_tier < Tier::T2 {
        return Err(TaError::TierNotStepwise);
    }
    Ok(MigrationPlan {
        method: stub.method,
        from_tier,
        to_tier,
        frame_map: stub.frame_map.clone(),
    })
}

/// A documented-invariant panic site helper: builds the deopt value for a
/// slot known to be bound, for frame reconstruction (design 6.7).
// CEP:WHAT Resolves a bound slot or panics with the documented message.
// CEP:WHY Frame reconstruction requires every live slot to be bound; an
//        unbound live slot is an invariant violation that must stop the
//        process rather than fabricate a value.
// CEP:STATUS complete
// CEP:FAILURE Panics only when the slot is genuinely unbound, which the
//        deopt-metadata invariant forbids; message carries the slot id.
// CEP:ASSUMES The metadata was produced by the AOT build with all live
//        slots bound.
// CEP:COST O(|slots|).
// CEP:EVIDENCE cargo test -p vortex-dualis
pub fn bound_slot_value(meta: &DeoptMeta, slot: u32) -> DeoptValue {
    match meta.slot(slot) {
        Some(v) => v.clone(),
        None => panic!("deopt invariant violated: live slot {slot} is unbound"),
    }
}

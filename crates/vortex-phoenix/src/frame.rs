// CEP:FILE crates/vortex-phoenix/src/frame.rs
// CEP:WHAT The deopt-metadata frame state model for swap migration: live
//        variables, region/effect state tokens, the held_monitors
//        extension, foreign code references, and the structured
//        guest-validation predicate DSL.
// CEP:WHY Phoenix migrates frames, not code; every migration decision
//        reads this state, and the certificates (anchor.rs) compare
//        exactly these fields against the new code's expectations.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Construction and evaluation are total; predicate evaluation
//        never panics on unbound slots (it reports failure instead).
// CEP:ASSUMES Live variables and tokens are stored sorted for canonical
//        set comparison; callers route through FrameState constructors.
// CEP:COST O(|live| + |tokens| + |monitors|) per frame operation.
// CEP:EVIDENCE cargo test -p vortex-phoenix
//! Frame state model for swap migration (Phoenix design 6.2, 6.6).
//!
//! A `FrameState` is the model of one live guest frame at a cooperative
//! safepoint, in the deopt-metadata frame format shared across tiers
//! (vortex-ir `DeoptMeta`). The `held_monitors` vector is the
//! Phoenix-owned deopt metadata extension: effect barriers use this
//! runtime truth instead of any static annotation.

use std::collections::BTreeSet;

use vortex_ir::{DeoptMeta, DeoptValue, Effect, Type};
use vortex_tier::Tier;

/// One live source-level variable at a safepoint. Ordering is by
/// (name, slot) for canonical set comparison; `vortex_ir::Type` carries
/// no order, so equality and the sort key deliberately omit it (the
/// certificate binds names and types, the canonical order binds names).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveVar {
    /// The deopt-metadata slot that carries the value.
    pub slot: u32,
    /// The source-level name; equality is by name and type.
    pub name: String,
    /// The static type of the value.
    pub ty: Type,
}

/// One region/effect state token held by a frame.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct StateToken {
    /// The region class the effect touched (numbered per the IR graph).
    pub region_class: u32,
    /// The effect kind observed on that region class.
    pub effect: Effect,
}

/// A reference to code that a frame will resume later: a return address
/// target or an FFI resume slot (residency design 6.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CodeRef {
    /// The function the reference points into.
    pub function: u32,
    /// The code version of that function.
    pub version: u32,
}

/// The model of one live guest frame at a cooperative safepoint.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameState {
    /// Model identity of the frame within the runtime snapshot.
    pub frame_id: u64,
    /// The function the frame executes.
    pub function: u32,
    /// The compiled code version the frame executes; 0 means T0.
    pub version: u32,
    /// The tier the frame currently runs at.
    pub tier: Tier,
    /// The anchor (old safepoint id) the frame is paused at.
    pub anchor: u32,
    /// Live variables at the safepoint, sorted by name.
    pub live: Vec<LiveVar>,
    /// State tokens held at the safepoint, sorted.
    pub tokens: Vec<StateToken>,
    /// Held-monitor set (deopt metadata extension, design 6.6); sorted.
    pub held_monitors: Vec<u64>,
    /// The materializable slot values (deopt metadata payload).
    pub values: DeoptMeta,
    /// Return addresses this frame holds into other code.
    pub return_into: Vec<CodeRef>,
    /// FFI resume slots this frame holds.
    pub ffi_resume: Vec<CodeRef>,
}

impl FrameState {
    /// A bare frame with empty live set, tokens, monitors, and references.
    // CEP:WHAT Constructs the minimal frame state.
    // CEP:WHY Builders keep test and runtime construction explicit.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn bare(frame_id: u64, function: u32, version: u32, anchor: u32) -> FrameState {
        FrameState {
            frame_id,
            function,
            version,
            tier: Tier::T0,
            anchor,
            live: Vec::new(),
            tokens: Vec::new(),
            held_monitors: Vec::new(),
            values: DeoptMeta::new(Vec::new()),
            return_into: Vec::new(),
            ffi_resume: Vec::new(),
        }
    }

    /// Sets the live set and returns the frame (builder style).
    // CEP:WHAT Replaces the live set.
    // CEP:WHY Certificates compare the live set as a sorted set.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(n log n) for the sort.
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn with_live(mut self, mut live: Vec<LiveVar>) -> FrameState {
        sort_live(&mut live);
        self.live = live;
        self
    }

    /// Sets the state tokens and returns the frame (builder style).
    // CEP:WHAT Replaces the token set.
    // CEP:WHY Token compatibility compares the tokens as a sorted set.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(n log n) for the sort.
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn with_tokens(mut self, mut tokens: Vec<StateToken>) -> FrameState {
        tokens.sort();
        self.tokens = tokens;
        self
    }

    /// Sets the held-monitor set and returns the frame (builder style).
    // CEP:WHAT Replaces the held-monitor set.
    // CEP:WHY Non-empty sets defer migration (effect barrier, 6.6).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(n log n) for the sort.
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn with_monitors(mut self, mut monitors: Vec<u64>) -> FrameState {
        monitors.sort();
        self.held_monitors = monitors;
        self
    }

    /// Sets the slot values and returns the frame (builder style).
    // CEP:WHAT Replaces the deopt payload.
    // CEP:WHY Re-entry transfers values out of this payload.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(entries).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn with_values(mut self, values: DeoptMeta) -> FrameState {
        self.values = values;
        self
    }

    /// Sets the tier and returns the frame (builder style).
    // CEP:WHAT Replaces the current tier.
    // CEP:WHY T0-resident frames record their tier for re-escalation.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn with_tier(mut self, tier: Tier) -> FrameState {
        self.tier = tier;
        self
    }

    /// Sets the held code references and returns the frame (builder style).
    // CEP:WHAT Replaces the return and FFI reference lists.
    // CEP:WHY Residency counts references into retired code (6.8).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(n log n) per list for the sort.
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn with_refs(
        mut self,
        mut return_into: Vec<CodeRef>,
        mut ffi_resume: Vec<CodeRef>,
    ) -> FrameState {
        return_into.sort();
        ffi_resume.sort();
        self.return_into = return_into;
        self.ffi_resume = ffi_resume;
        self
    }

    /// Whether the frame sits inside an effect barrier: a non-empty
    /// held-monitor set (design 6.6, runtime truth).
    // CEP:WHAT Reports the effect-barrier condition.
    // CEP:WHY Barrier frames defer migration; this is the single gate.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn in_barrier(&self) -> bool {
        !self.held_monitors.is_empty()
    }
}

/// A structured guest-validation predicate (design 6.6): publication never
/// evaluates guest-expressive checks, so migration safepoints evaluate
/// this per frame. The v1 DSL is a fixed set of slot tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuestPredicate {
    /// The predicate is satisfied by every frame.
    AlwaysTrue,
    /// The slot must be bound to the given integer constant.
    SlotIsInt { slot: u32, value: i64 },
    /// The slot must not be bound to the NV-1 undefined special.
    SlotDefined { slot: u32 },
}

impl GuestPredicate {
    /// Evaluates the predicate against one frame's materialized state.
    /// An unbound slot fails the predicate (a defined outcome, not an
    /// error): the frame keeps its natural-exit residency.
    // CEP:WHAT Evaluates the structured predicate against frame values.
    // CEP:WHY Semantic validation is per frame at migration safepoints;
    //        publication-time validation must never see guest state.
    // CEP:STATUS complete
    // CEP:FAILURE Unbound slots fail the predicate instead of panicking.
    // CEP:ASSUMES The predicate references the frame's slot numbering.
    // CEP:COST O(log |slots|) per slot lookup.
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn evaluate(&self, frame: &FrameState) -> bool {
        match *self {
            GuestPredicate::AlwaysTrue => true,
            GuestPredicate::SlotIsInt { slot, value } => {
                matches!(frame.values.slot(slot), Some(DeoptValue::Int(v)) if *v == value)
            }
            GuestPredicate::SlotDefined { slot } => {
                !matches!(frame.values.slot(slot), None | Some(DeoptValue::Undefined))
            }
        }
    }
}

/// The canonical order for live sets: by source name, then by the deopt
/// slot that carries the value.
// CEP:WHAT Sorts a live set into canonical order.
// CEP:WHY Set comparisons need a deterministic order; `vortex_ir::Type`
//        has no `Ord`, so the derive is replaced by this explicit key.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(n log n).
// CEP:EVIDENCE cargo test -p vortex-phoenix
pub fn sort_live(live: &mut [LiveVar]) {
    live.sort_by(|a, b| a.name.cmp(&b.name).then(a.slot.cmp(&b.slot)));
}

/// Live-set equality by name and type (certificate half one, design 6.4).
// CEP:WHAT Compares two live sets as name-and-type sets.
// CEP:WHY The certificate guarantees state equivalence only when the
//        new code expects exactly the variables the old state holds.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Inputs are sorted (FrameState and FrameExpectation keep
//        their lists sorted).
// CEP:COST O(min(|a|, |b|)).
// CEP:EVIDENCE cargo test -p vortex-phoenix
pub fn live_set_equal(a: &[LiveVar], b: &[LiveVar]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter()
        .zip(b.iter())
        .all(|(x, y)| x.name == y.name && x.ty == y.ty)
}

/// State-token compatibility (certificate half two, design 6.4): the old
/// tokens must match the stub's expected tokens exactly as
/// (region class, effect kind) pairs, so the new code never stores into a
/// region it assumes unobserved and never misses a token it expects.
// CEP:WHAT Compares old and expected token sets for exact compatibility.
// CEP:WHY Set equality on (region_class, effect) pairs encodes both
//        directions of the design rule in one comparison.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Inputs are sorted sets.
// CEP:COST O(min(|a|, |b|)).
// CEP:EVIDENCE cargo test -p vortex-phoenix
pub fn tokens_compatible(old: &[StateToken], expected: &[StateToken]) -> bool {
    let old_set: BTreeSet<&StateToken> = old.iter().collect();
    let expected_set: BTreeSet<&StateToken> = expected.iter().collect();
    old_set == expected_set
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Live-set equality ignores slot numbers but honors types.
    // CEP:WHAT Tests live_set_equal.
    // CEP:WHY Certificates bind names and types, not slot ids.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    #[test]
    fn live_set_ignores_slots() {
        let a = vec![LiveVar {
            slot: 3,
            name: "x".into(),
            ty: Type::Int64,
        }];
        let b = vec![LiveVar {
            slot: 9,
            name: "x".into(),
            ty: Type::Int64,
        }];
        let c = vec![LiveVar {
            slot: 3,
            name: "x".into(),
            ty: Type::Int32,
        }];
        assert!(live_set_equal(&a, &b));
        assert!(!live_set_equal(&a, &c));
    }

    /// Token compatibility is exact set equality.
    // CEP:WHAT Tests tokens_compatible.
    // CEP:WHY Extra or missing tokens must fail the certificate.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    #[test]
    fn tokens_require_exact_sets() {
        let tok = |r: u32, e: Effect| StateToken {
            region_class: r,
            effect: e,
        };
        let old = vec![tok(1, Effect::MemWrite)];
        let same = vec![tok(1, Effect::MemWrite)];
        let extra = vec![tok(1, Effect::MemWrite), tok(2, Effect::MemRead)];
        let missing = vec![];
        assert!(tokens_compatible(&old, &same));
        assert!(!tokens_compatible(&old, &extra));
        assert!(!tokens_compatible(&old, &missing));
    }

    /// Predicate evaluation reports failure on unbound and undefined slots.
    // CEP:WHAT Tests GuestPredicate evaluation.
    // CEP:WHY Unbound slots are a defined refusal, never a panic.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    #[test]
    fn predicate_unbound_slot_fails() {
        let frame = FrameState::bare(0, 1, 1, 10)
            .with_values(DeoptMeta::new(vec![(4u32, DeoptValue::Int(7))]));
        let ok = GuestPredicate::SlotIsInt { slot: 4, value: 7 };
        let bad = GuestPredicate::SlotIsInt { slot: 4, value: 8 };
        let missing = GuestPredicate::SlotDefined { slot: 9 };
        assert!(ok.evaluate(&frame));
        assert!(!bad.evaluate(&frame));
        assert!(!missing.evaluate(&frame));
    }
}

// CEP:FILE crates/vortex-phoenix/src/anchor.rs
// CEP:WHAT Migration maps and certificates: the anchor diff input
//        interface, per-anchor state expectations, the T0 reasons, and
//        the total per-frame decision function (design 6.4).
// CEP:WHY The anchor diff is a compilation heuristic; the certificates
//        (live-set equality plus state-token compatibility) turn each
//        mapped anchor into a migration oracle or route it to T0.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Construction returns MapError on stub emission failures;
//        decide is total and never panics on any frame state.
// CEP:ASSUMES The anchor diff is aligned by the DICE shared service;
//        Phoenix checks the certificates, it never trusts the alignment.
// CEP:COST O(|anchors|) map construction; O(|candidates|) per decision.
// CEP:EVIDENCE cargo test -p vortex-phoenix
//! Migration maps and certificates (Phoenix design 6.4).
//!
//! M is a partial function from (old safepoint, frame state) to (new
//! resume stub, new frame state). Totality is by construction: a
//! certified-mapped decision, a T0 materialization with a reason, or a
//! T0 materialization because the mapping is not derivable. There is no
//! fourth outcome (invariant 1).

use std::collections::BTreeMap;
use std::collections::BTreeSet;

use vortex_tier::Tier;

use crate::frame::{live_set_equal, sort_live, tokens_compatible, FrameState, LiveVar, StateToken};
use crate::stub::{emit_stub, ResumeStub, StubError};

/// The role an anchor plays in the old or new code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorRole {
    /// A loop-header anchor.
    LoopHeader,
    /// A deoptimization safepoint anchor.
    Safepoint,
    /// A call-return anchor.
    CallReturn,
}

/// An old-code anchor: (instruction id, role).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OldAnchor {
    /// The old instruction id of the safepoint.
    pub id: u32,
    /// The role of the anchor.
    pub role: AnchorRole,
}

impl OldAnchor {
    /// Builds an old anchor.
    // CEP:WHAT Constructs an old anchor.
    // CEP:WHY Swap requests list the old safepoints for trampoline counts.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn new(id: u32, role: AnchorRole) -> OldAnchor {
        OldAnchor { id, role }
    }
}

/// The state expectations one new anchor has at re-entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameExpectation {
    /// The expected live set (sorted by name).
    pub live: Vec<LiveVar>,
    /// The expected state tokens (sorted).
    pub tokens: Vec<StateToken>,
    /// Whether the anchor supports a single-frame continuation (design
    /// 6.5: multi-frame call-continuation reconstruction is T0 in v1).
    pub single_frame: bool,
}

impl FrameExpectation {
    /// A resumable single-frame expectation.
    // CEP:WHAT Constructs a single-frame expectation.
    // CEP:WHY Most certified anchors resume one frame.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(n log n) for the sorts.
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn new(live: Vec<LiveVar>, tokens: Vec<StateToken>) -> FrameExpectation {
        FrameExpectation {
            live: sorted_live(live),
            tokens: sorted_tokens(tokens),
            single_frame: true,
        }
    }

    /// An anchor that would need a multi-frame call continuation.
    // CEP:WHAT Constructs a multi-frame expectation.
    // CEP:WHY Inline-boundary scope: such anchors route to T0 in v1.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(n log n) for the sorts.
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn multi(live: Vec<LiveVar>, tokens: Vec<StateToken>) -> FrameExpectation {
        FrameExpectation {
            live: sorted_live(live),
            tokens: sorted_tokens(tokens),
            single_frame: false,
        }
    }
}

/// A new-code anchor with optional migration expectations. An absent
/// expectation means the certificate's semantic checks were not
/// derivable for this anchor (structural identity without certificate).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAnchor {
    /// The new instruction id of the anchor.
    pub id: u32,
    /// The role of the anchor.
    pub role: AnchorRole,
    /// The tier whose resume stub serves this anchor.
    pub tier: Tier,
    /// The state expectation, when derivable.
    pub expectation: Option<FrameExpectation>,
}

impl NewAnchor {
    /// An anchor without derivable expectations (always T0).
    // CEP:WHAT Constructs a bare new anchor.
    // CEP:WHY Structural identity without certificate is a defined path.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn bare(id: u32) -> NewAnchor {
        NewAnchor {
            id,
            role: AnchorRole::Safepoint,
            tier: Tier::T0,
            expectation: None,
        }
    }

    /// An anchor with a state expectation.
    // CEP:WHAT Constructs a resumable new anchor.
    // CEP:WHY Certified re-entry needs expectations to check.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn resumable(id: u32, tier: Tier, expectation: FrameExpectation) -> NewAnchor {
        NewAnchor {
            id,
            role: AnchorRole::Safepoint,
            tier,
            expectation: Some(expectation),
        }
    }
}

/// The anchor diff input interface: the shared DICE service delivers the
/// alignment of old anchors to new anchors (zero, one, or several targets
/// per old anchor). Phoenix consumes this plain data and adds the
/// certificates; it never derives maps from anything weaker.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AnchorDiff {
    map: BTreeMap<u32, Vec<u32>>,
}

impl AnchorDiff {
    /// Builds the diff from old-to-new anchor id pairs.
    // CEP:WHAT Constructs the anchor diff.
    // CEP:WHY The DICE interface delivers pairs; sorted targets keep
    //        decision order deterministic.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(|pairs| * |targets|).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn from_pairs(pairs: Vec<(u32, Vec<u32>)>) -> AnchorDiff {
        let mut map = BTreeMap::new();
        for (old, targets) in pairs {
            let mut t = targets;
            t.sort();
            map.insert(old, t);
        }
        AnchorDiff { map }
    }

    /// The new anchor ids an old anchor aligns with (empty when none).
    // CEP:WHAT Reads one old anchor's targets.
    // CEP:WHY Decision iteration uses the target list directly.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(log |map|).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn targets(&self, old: u32) -> &[u32] {
        self.map.get(&old).map(|v| v.as_slice()).unwrap_or(&[])
    }

    /// The old anchor ids present in the diff.
    // CEP:WHAT Iterates the diff's old anchors.
    // CEP:WHY Coverage checks walk this set.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1) to create the iterator.
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn old_anchors(&self) -> impl Iterator<Item = u32> + '_ {
        self.map.keys().copied()
    }
}

/// Why a frame takes the T0 materialization path (each reason is a
/// defined outcome recorded by the migration report).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum T0Reason {
    /// The old anchor has no mapped new anchor at all.
    NoMappedAnchor,
    /// The mapped anchor's semantic checks were not derivable.
    NotDerivable,
    /// Slot structure changed (removed slots, reordered loops, changed
    /// signatures).
    StructuralChange,
    /// The certificate failed: live-set equality and/or token
    /// compatibility did not hold.
    CertificateFailed {
        /// Whether the live-set half held.
        live_set: bool,
        /// Whether the token half held.
        tokens: bool,
    },
    /// Re-entry would need a multi-frame call continuation (v1 T0
    /// territory, design 6.5).
    MultiFrameContinuation,
}

/// One candidate edge of the migration map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapEdge {
    /// The old anchor id.
    pub old_anchor: u32,
    /// The aligned new anchor id.
    pub new_anchor: u32,
}

/// The decision for one frame state at one old anchor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrameDecision {
    /// Certified re-entry through the named resume stub.
    Certified {
        /// The resume stub id.
        stub_id: u32,
        /// The new anchor to resume at.
        new_anchor: u32,
    },
    /// Materialize to T0 with the recorded reason.
    MaterializeT0 {
        /// Why the fast path was refused.
        reason: T0Reason,
    },
}

/// The migration map M for one swap (design 6.4).
#[derive(Debug, Clone, Default)]
pub struct MigrationMap {
    /// The swapped function.
    pub function: u32,
    /// The code version the map migrates out of.
    pub old_version: u32,
    /// The code version the map migrates into.
    pub new_version: u32,
    /// Candidate edges from old anchors to new anchors.
    pub edges: Vec<MapEdge>,
    /// The new anchors with their expectations.
    pub new_anchors: Vec<NewAnchor>,
    /// The emitted resume stubs, keyed by stub id.
    pub stubs: BTreeMap<u32, ResumeStub>,
}

impl MigrationMap {
    /// The stub with the given id, if the map emitted one.
    // CEP:WHAT Looks up a resume stub.
    // CEP:WHY Frame updates read the stub's tier and anchor.
    // CEP:STATUS complete
    // CEP:FAILURE None for unknown ids.
    // CEP:ASSUMES None.
    // CEP:COST O(|stubs|).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn stub(&self, stub_id: u32) -> Option<&ResumeStub> {
        self.stubs.get(&stub_id)
    }

    /// Decides the outcome for one frame state. Totality invariant 1:
    /// the result is always certified-mapped or T0 with a reason; there
    /// is no fourth outcome.
    // CEP:WHAT Runs the certificate cascade for one frame.
    // CEP:WHY Migration decisions must be total and deterministic; the
    //        first certified candidate wins, candidates ordered by id.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; unmatched states get a defined T0 reason.
    // CEP:ASSUMES The frame's live list and tokens are sorted.
    // CEP:COST O(|candidates| * (|live| + |tokens|)).
    // CEP:ID: PHOENIX-a04
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn decide(&self, frame: &FrameState) -> FrameDecision {
        let candidates: Vec<&MapEdge> = self
            .edges
            .iter()
            .filter(|e| e.old_anchor == frame.anchor)
            .collect();
        if candidates.is_empty() {
            return FrameDecision::MaterializeT0 {
                reason: T0Reason::NoMappedAnchor,
            };
        }
        let mut first_failure = T0Reason::NotDerivable;
        for edge in candidates {
            let Some(anchor) = self.new_anchors.iter().find(|a| a.id == edge.new_anchor) else {
                continue;
            };
            let Some(expected) = anchor.expectation.as_ref() else {
                continue;
            };
            if !expected.single_frame {
                first_failure = T0Reason::MultiFrameContinuation;
                continue;
            }
            if !same_name_set(&frame.live, &expected.live) {
                first_failure = T0Reason::StructuralChange;
                continue;
            }
            let live_ok = live_set_equal(&frame.live, &expected.live);
            let tokens_ok = tokens_compatible(&frame.tokens, &expected.tokens);
            if live_ok && tokens_ok {
                if let Some(stub) = self.stubs.values().find(|s| s.new_anchor == anchor.id) {
                    return FrameDecision::Certified {
                        stub_id: stub.stub_id,
                        new_anchor: anchor.id,
                    };
                }
            }
            first_failure = T0Reason::CertificateFailed {
                live_set: live_ok,
                tokens: tokens_ok,
            };
        }
        FrameDecision::MaterializeT0 {
            reason: first_failure,
        }
    }

    /// The old anchors (from the swap's anchor list) that carry no map
    /// edge. Empty means the map is total over the anchor set.
    // CEP:WHAT Reports uncovered old anchors.
    // CEP:WHY Invariant 1 is checked by construction over the diff.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(|old anchors| * |edges|).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn coverage_gaps(&self, old_anchors: &[OldAnchor]) -> Vec<u32> {
        old_anchors
            .iter()
            .filter(|a| !self.edges.iter().any(|e| e.old_anchor == a.id))
            .map(|a| a.id)
            .collect()
    }
}

/// Allocates stub ids within one map construction.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StubFactory {
    next: u32,
}

impl StubFactory {
    /// Mints the next stub id.
    // CEP:WHAT Allocates one stub id.
    // CEP:WHY Stub ids are unique per map.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Fewer than u32::MAX stubs per map.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn allocate(&mut self) -> u32 {
        let id = self.next;
        self.next += 1;
        id
    }

    /// How many stubs were allocated so far.
    // CEP:WHAT Reports the allocation count.
    // CEP:WHY Cost accounting reads the stub count.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn emitted(&self) -> u32 {
        self.next
    }
}

/// Errors from map construction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MapError {
    /// A resume stub could not be emitted.
    Stub(StubError),
}

impl From<StubError> for MapError {
    // CEP:WHAT Converts stub errors into map errors.
    // CEP:WHY Construction reports the stub failure verbatim.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    fn from(e: StubError) -> MapError {
        MapError::Stub(e)
    }
}

impl std::fmt::Display for MapError {
    // CEP:WHAT Renders a map error.
    // CEP:WHY Diagnostics must name the failing stub.
    // CEP:STATUS complete
    // CEP:FAILURE Formatter errors only.
    // CEP:ASSUMES None.
    // CEP:COST O(fields).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MapError::Stub(e) => write!(f, "migration map stub failure: {e}"),
        }
    }
}

impl std::error::Error for MapError {}

/// Builds the migration map for one swap: candidate edges from the
/// anchor diff, plus one resume stub per resumable new anchor (design
/// 6.4; stub emission is the migration-respecting compilation mode).
// CEP:WHAT Constructs the migration map and its stubs.
// CEP:WHY Steps 3 and 4 of the swap pipeline produce M before validation.
// CEP:STATUS complete
// CEP:FAILURE MapError when a stub plan is not derivable.
// CEP:ASSUMES The diff and the anchor lists describe the same swap.
// CEP:COST O(|diff| + |new anchors| * |live|).
// CEP:ID: PHOENIX-a03
// CEP:EVIDENCE cargo test -p vortex-phoenix
pub fn build_migration_map(
    function: u32,
    old_version: u32,
    new_version: u32,
    diff: &AnchorDiff,
    new_anchors: &[NewAnchor],
    factory: &mut StubFactory,
) -> Result<MigrationMap, MapError> {
    let mut edges = Vec::new();
    for old in diff.old_anchors() {
        for new_anchor in diff.targets(old) {
            edges.push(MapEdge {
                old_anchor: old,
                new_anchor: *new_anchor,
            });
        }
    }
    let mut stubs = BTreeMap::new();
    for anchor in new_anchors {
        let Some(expected) = anchor.expectation.as_ref() else {
            continue;
        };
        if !expected.single_frame {
            continue;
        }
        let id = factory.allocate();
        let stub = emit_stub(id, anchor)?;
        stubs.insert(id, stub);
    }
    Ok(MigrationMap {
        function,
        old_version,
        new_version,
        edges,
        new_anchors: new_anchors.to_vec(),
        stubs,
    })
}

/// Whether two live sets have the same variable names (slot structure).
// CEP:WHAT Compares live sets by name only.
// CEP:WHY Structural identity is the name-level check; the certificate's
//        live-set equality adds the types on top of it.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(|a| + |b|).
// CEP:EVIDENCE cargo test -p vortex-phoenix
fn same_name_set(a: &[LiveVar], b: &[LiveVar]) -> bool {
    let sa: BTreeSet<&str> = a.iter().map(|v| v.name.as_str()).collect();
    let sb: BTreeSet<&str> = b.iter().map(|v| v.name.as_str()).collect();
    sa == sb
}

/// Sorts a live list into canonical order.
// CEP:WHAT Sorts live variables.
// CEP:WHY Set comparisons need canonical order.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(n log n).
// CEP:EVIDENCE cargo test -p vortex-phoenix
fn sorted_live(mut live: Vec<LiveVar>) -> Vec<LiveVar> {
    sort_live(&mut live);
    live
}

/// Sorts a token list into canonical order.
// CEP:WHAT Sorts state tokens.
// CEP:WHY Set comparisons need canonical order.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(n log n).
// CEP:EVIDENCE cargo test -p vortex-phoenix
fn sorted_tokens(mut tokens: Vec<StateToken>) -> Vec<StateToken> {
    tokens.sort();
    tokens
}

// CEP:FILE crates/vortex-phoenix/src/dispatch.rs
// CEP:WHAT Version dispatch and publication: the per-function version
//        table whose entries are single packed words, the prepared
//        publication with its patch records, and the O(1) static
//        validation publication runs (design 6.3 steps 5-6, 6.6, 6.7).
// CEP:WHY Publish atomicity (invariant 4) needs a one-word flip after
//        patch rewiring; static checks must abort the swap before any
//        visible state changes.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE static_validate returns typed StaticReject values; the
//        table returns Option for unknown functions; neither panics.
// CEP:ASSUMES One writer flips a function's word at a time (the swap
//        gate serializes swaps per function).
// CEP:COST O(1) dispatch (one atomic load) and O(1) flip; validation O(1).
// CEP:EVIDENCE cargo test -p vortex-phoenix
//! Version dispatch, publication atomicity, and static validation.

use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use vortex_ugb::CapReq;

use crate::anchor::OldAnchor;
use crate::migrate::AdoptionModel;

/// The registry facts publication-time static validation reads. Only
/// registry facts are allowed here: guest-expressive predicates are
/// evaluated per frame at migration safepoints (design 6.6).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StaticFacts {
    /// The live descriptor version in the registry.
    pub current_descriptor_version: u32,
    /// The capabilities the registry grants.
    pub capabilities_present: BTreeSet<CapReq>,
    /// The old-layout residency census (design 6.7).
    pub old_layout_residency: u64,
}

/// The version constraints the new unit carries (design 6.6).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VersionConstraint {
    /// The minimum descriptor version the new code accepts.
    pub min_descriptor_version: u32,
    /// The capabilities the new code requires.
    pub required_caps: Vec<CapReq>,
    /// Whether the new code speculates on the newest field layout.
    pub layout_speculative: bool,
    /// The optional guest predicate evaluated per frame at migration.
    pub predicate: Option<crate::frame::GuestPredicate>,
}

/// Static validation rejections; each aborts the swap before publication.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StaticReject {
    /// The registry descriptor is older than the constraint requires.
    DescriptorTooOld {
        /// The registry version.
        have: u32,
        /// The required minimum.
        need: u32,
    },
    /// A required capability is not granted.
    MissingCapability(CapReq),
    /// The new code speculates on layouts while old-layout residency is
    /// non-zero (design 6.7: layout-unspeculating until census zero).
    LayoutSpeculationOnOldResidency,
}

impl fmt::Display for StaticReject {
    // CEP:WHAT Renders a static rejection.
    // CEP:WHY Diagnostics must name the failed O(1) check.
    // CEP:STATUS complete
    // CEP:FAILURE Formatter errors only.
    // CEP:ASSUMES None.
    // CEP:COST O(fields).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StaticReject::DescriptorTooOld { have, need } => {
                write!(f, "descriptor version {have} is below the required {need}")
            }
            StaticReject::MissingCapability(c) => write!(f, "missing capability {c:?}"),
            StaticReject::LayoutSpeculationOnOldResidency => {
                write!(f, "layout speculation requires zero old-layout residency")
            }
        }
    }
}

impl std::error::Error for StaticReject {}

/// Runs the publication-time static validation: descriptor versions,
/// capability requirements, and the layout-census rule. Guest predicates
/// never run here (invariant on the pause structure, design 6.6).
// CEP:WHAT Performs the O(1) static checks of pipeline step 5.
// CEP:WHY Step 5 can abort the swap cleanly before publication.
// CEP:STATUS complete
// CEP:FAILURE StaticReject naming the first failed check.
// CEP:ASSUMES Facts come from the registry, not from guest state.
// CEP:COST O(|required caps|).
// CEP:EVIDENCE cargo test -p vortex-phoenix
pub fn static_validate(
    constraint: &VersionConstraint,
    facts: &StaticFacts,
) -> Result<(), StaticReject> {
    if facts.current_descriptor_version < constraint.min_descriptor_version {
        return Err(StaticReject::DescriptorTooOld {
            have: facts.current_descriptor_version,
            need: constraint.min_descriptor_version,
        });
    }
    for cap in &constraint.required_caps {
        if !facts.capabilities_present.contains(cap) {
            return Err(StaticReject::MissingCapability(*cap));
        }
    }
    if constraint.layout_speculative && facts.old_layout_residency > 0 {
        return Err(StaticReject::LayoutSpeculationOnOldResidency);
    }
    Ok(())
}

/// Packs an epoch and a version into the one dispatch word.
// CEP:WHAT Packs (epoch, version) into u64.
// CEP:WHY The version-table flip must be a single atomic store.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Versions fit in 32 bits.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-phoenix
pub fn pack(epoch: u32, version: u32) -> u64 {
    ((epoch as u64) << 32) | version as u64
}

/// Unpacks a dispatch word into (epoch, version).
// CEP:WHAT Unpacks the dispatch word.
// CEP:WHY Dispatch reports both parts for observability.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The word came from pack.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-phoenix
pub fn unpack(word: u64) -> (u32, u32) {
    ((word >> 32) as u32, (word & 0xffff_ffff) as u32)
}

/// One observed dispatch decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dispatch {
    /// The code version new calls run at.
    pub version: u32,
    /// The publication epoch that installed it.
    pub epoch: u64,
}

/// The per-function version table. Each entry is one atomic word, so the
/// publication flip is a single store (invariant 4) and dispatch is one
/// atomic load.
#[derive(Debug, Default)]
pub struct VersionTable {
    words: RwLock<HashMap<u32, Arc<AtomicU64>>>,
}

impl VersionTable {
    /// Installs the first version for a function (epoch 1).
    // CEP:WHAT Inserts a function's first dispatch word.
    // CEP:WHY The table starts empty; the runtime installs at setup.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES One installer per function.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn install(&self, function: u32, version: u32) {
        let word = Arc::new(AtomicU64::new(pack(1, version)));
        self.words
            .write()
            .expect("version table lock")
            .insert(function, word);
    }

    /// Dispatches new calls: one atomic load of the function's word.
    // CEP:WHAT Reads the current version entry.
    // CEP:WHY Erlang OTP semantics: new calls take the new code.
    // CEP:STATUS complete
    // CEP:FAILURE None for unknown functions.
    // CEP:ASSUMES None.
    // CEP:COST O(1) plus one map lookup.
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn dispatch(&self, function: u32) -> Option<Dispatch> {
        let word = self
            .words
            .read()
            .expect("version table lock")
            .get(&function)
            .cloned()?;
        let (epoch, version) = unpack(word.load(Ordering::Acquire));
        Some(Dispatch {
            version,
            epoch: epoch as u64,
        })
    }

    /// Flips the function's entry in one atomic store and returns the
    /// previous packed word.
    // CEP:WHAT Performs the atomic publication flip.
    // CEP:WHY Invariant 4: no thread observes partially published code.
    // CEP:STATUS complete
    // CEP:FAILURE None for unknown functions.
    // CEP:ASSUMES Patch rewiring completed before this call.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn flip(&self, function: u32, version: u32) -> Option<u64> {
        let word = self
            .words
            .read()
            .expect("version table lock")
            .get(&function)
            .cloned()?;
        word.fetch_update(Ordering::AcqRel, Ordering::Acquire, |w| {
            let (epoch, _) = unpack(w);
            Some(pack(epoch.saturating_add(1), version))
        })
        .ok()
    }

    /// Whether the function has an entry.
    // CEP:WHAT Reports table presence.
    // CEP:WHY Swap requests refuse unknown functions.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn installed(&self, function: u32) -> bool {
        self.words
            .read()
            .expect("version table lock")
            .contains_key(&function)
    }
}

/// A prepared publication: patch rewiring is complete, the map is built,
/// and only the atomic flip remains (pipeline step 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingPublication {
    /// The swapped function.
    pub function: u32,
    /// The version being retired.
    pub old_version: u32,
    /// The version being published.
    pub new_version: u32,
    /// The escape-trampoline patches, one per old safepoint or return
    /// point for opt-in re-entry deployments (5 bytes each, design
    /// 6.10). Empty for natural-exit-only swaps.
    pub patches: Vec<u32>,
}

/// Prepares the patch set: opt-in re-entry patches one trampoline per
/// old anchor; the natural-exit model patches nothing (dispatch table
/// only, design 6.10 cost accounting).
// CEP:WHAT Builds the pending publication patch list.
// CEP:WHY Patch rewiring completes before the table flip.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The anchor list covers the old safepoints.
// CEP:COST O(|old anchors|).
// CEP:EVIDENCE cargo test -p vortex-phoenix
pub fn prepare_publication(
    function: u32,
    old_version: u32,
    new_version: u32,
    adoption: AdoptionModel,
    old_anchors: &[OldAnchor],
) -> PendingPublication {
    let patches = match adoption {
        AdoptionModel::OptimizedReEntry => old_anchors.iter().map(|a| a.id).collect(),
        AdoptionModel::NaturalExit => Vec::new(),
    };
    PendingPublication {
        function,
        old_version,
        new_version,
        patches,
    }
}

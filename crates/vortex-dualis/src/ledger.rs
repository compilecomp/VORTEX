// CEP:FILE crates/vortex-dualis/src/ledger.rs
// CEP:WHAT The Speculation Ledger: the closed assumption-kind registry K,
//        build-time entry construction with registry-closure checking, the
//        sealing test, per-kind indexes, and runtime event handling
//        (design 6.4, 6.5).
// CEP:WHY Design goal 5: no assumption exists without an inline runtime
//        check or a world-mode proof; the ledger is the single registry
//        that makes that property constructible and machine-checkable.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Registration of an assumption outside K is a build error;
//        sealing a profile-biased assumption is a build error; runtime
//        events return effects and never panic.
// CEP:ASSUMES Entry ids equal their insertion-order index in `entries`.
// CEP:COST Registration O(log |entries|); event consult O(log |index|) +
//        O(dependent entries); BTreeMap chosen over a hash map because
//        invalidation order must be deterministic across runs.
// CEP:EVIDENCE cargo test -p vortex-dualis
//! Speculation Ledger and the closed assumption-kind registry (design 6.4).
//!
//! The registry K is closed: the eleven kinds below are the only keys a
//! build-time emitter may supply. An assumption whose kind key is absent
//! from the registry is refused at construction (invariant 1), so no
//! ledger entry can exist without a defined runtime treatment. Ledger
//! events consult a per-kind index and invalidate only dependent code
//! ranges, keeping violation handling O(dependent entries), not
//! O(total entries) (design constraint, section 1).

use std::collections::BTreeMap;

/// The world mode fixed at boot (design 6.4 sealing test).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorldMode {
    /// Closed world: no dynamic loading, no eval, no reflective mutation,
    /// no polyglot subclassing; attempts raise a defined refusal.
    Closed,
    /// Open world: dynamic edge cases are admitted; sealed assumptions
    /// from the image are unsealed by boot re-qualification (6.5).
    Open,
}

/// One epoch family; a violation of an epoch-comparable assumption bumps
/// its family counter (design 6.2 Definitions).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EpochFamily {
    /// Class-hierarchy epoch: overrides, subclass registration, redefines.
    ClassHierarchy,
    /// Object-shape epoch: shape transitions.
    Shape,
    /// Capability epoch: GCT growth or attenuation affecting token identity.
    Capability,
    /// Vtable-layout epoch: member additions changing vtable offsets.
    Layout,
}

/// Global epoch counters, one per assumption family (design 6.2).
#[derive(Debug, Clone, Copy, Default)]
pub struct EpochTable {
    /// Monotonic counters indexed by [`EpochFamily`].
    epochs: [u64; 4],
}

impl EpochTable {
    /// The current epoch of a family.
    // CEP:WHAT Reads the epoch counter of one family.
    // CEP:WHY Guarded sites capture this value as their expected epoch.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn current(&self, family: EpochFamily) -> u64 {
        self.epochs[family as usize]
    }

    /// Bumps a family epoch; the returned pair is (old, new).
    // CEP:WHAT Increments one family counter and reports the transition.
    // CEP:WHY Violation equals bump (design 6.2); guarded sites then fail
    //        their inline compare without any stop-the-world pause.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; the counter saturates at u64::MAX.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    // CEP:ID: DUALIS-a07
    pub fn bump(&mut self, family: EpochFamily) -> (u64, u64) {
        let slot = &mut self.epochs[family as usize];
        let old = *slot;
        *slot = old.saturating_add(1);
        (old, *slot)
    }

    /// The guarded-site compare: does the family still hold `expected`?
    // CEP:WHAT Evaluates one inline epoch guard.
    // CEP:WHY Guarded-entry totality (invariant 2): every non-sealed site
    //        pays exactly this one load-and-compare.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1); L1-resident counter, measured-noise class per 6.9.
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn check(&self, family: EpochFamily, expected: u64) -> bool {
        self.epochs[family as usize] == expected
    }
}

/// Runtime treatment of an assumption kind (design 6.4 table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Treatment {
    /// Cheaply checkable: guarded inline at every site by an epoch compare.
    InlineGuard(EpochFamily),
    /// Non-epoch-comparable: the event source consults the per-kind index
    /// and invalidates dependent ranges before any dependent code runs.
    LedgerEvent,
}

/// The closed registry of assumption kinds (design 6.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AssumptionKind {
    /// No override of `target` will be registered.
    NoOverride,
    /// No subclass of `class` will be registered (eval, reflection,
    /// polyglot subclassing included).
    NoSubclass,
    /// `class` is initialized once and for all by the snapshot.
    ClassInitialized,
    /// `field` holds a build-time constant; reflection writes violate it.
    ConstField,
    /// The object shape is stable against transitions.
    ShapeStable,
    /// The unit is never redefined.
    NoRedefine,
    /// Capability growth or attenuation never changes token identity.
    CapabilityFamilyStable,
    /// No dynamic FFI handler is registered for the unit.
    NoNewHandler,
    /// The vtable layout offsets stay unchanged.
    VtableLayoutStable,
    /// No new UGB load touches the type (consumed by the SOA legality
    /// check of the CAMT subsystem).
    NoNewUses,
    /// The BTI-unserializable object is not replaced at snapshot.
    BtiReconstruction,
}

impl AssumptionKind {
    /// The registry key of the kind; keys are fixed by design 6.4 table
    /// order and form the closed set accepted by [`KindRegistry`].
    // CEP:WHAT Reports the stable u16 registry key of the kind.
    // CEP:WHY Build-time emitters reference kinds by key; the registry
    //        resolves keys to kinds, making unregistered keys unrepresentable.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub const fn kind_key(self) -> u16 {
        match self {
            AssumptionKind::NoOverride => 0,
            AssumptionKind::NoSubclass => 1,
            AssumptionKind::ClassInitialized => 2,
            AssumptionKind::ConstField => 3,
            AssumptionKind::ShapeStable => 4,
            AssumptionKind::NoRedefine => 5,
            AssumptionKind::CapabilityFamilyStable => 6,
            AssumptionKind::NoNewHandler => 7,
            AssumptionKind::VtableLayoutStable => 8,
            AssumptionKind::NoNewUses => 9,
            AssumptionKind::BtiReconstruction => 10,
        }
    }

    /// The runtime treatment of the kind (design 6.4 table column 3).
    // CEP:WHAT Classifies the kind as inline-guarded or ledger-event.
    // CEP:WHY Cheaply-checkable kinds become epoch compares at every site;
    //        the rest must be invalidated via the ledger before dependent
    //        code runs (invariant 2).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    // CEP:ID: DUALIS-a01
    pub const fn treatment(self) -> Treatment {
        match self {
            AssumptionKind::NoOverride | AssumptionKind::NoSubclass => {
                Treatment::InlineGuard(EpochFamily::ClassHierarchy)
            }
            AssumptionKind::ShapeStable => Treatment::InlineGuard(EpochFamily::Shape),
            AssumptionKind::CapabilityFamilyStable => {
                Treatment::InlineGuard(EpochFamily::Capability)
            }
            AssumptionKind::VtableLayoutStable => Treatment::InlineGuard(EpochFamily::Layout),
            AssumptionKind::ClassInitialized
            | AssumptionKind::ConstField
            | AssumptionKind::NoRedefine
            | AssumptionKind::NoNewHandler
            | AssumptionKind::NoNewUses
            | AssumptionKind::BtiReconstruction => Treatment::LedgerEvent,
        }
    }

    /// The sealing test per kind: is the validation event impossible in the
    /// closed world, where dynamic loading, eval, reflective mutation, and
    /// polyglot subclassing are refused (design 6.4)?
    // CEP:WHAT Decides whether the kind's validation event can be proven
    //        impossible by the closed-world definition.
    // CEP:WHY World-sealed assumptions emit zero checks (invariant 3);
    //        kinds whose events occur in ordinary execution can never be
    //        sealed. Profile bias is checked separately on the entry, so a
    //        profile-biased entry of a sealable kind stays guarded (the
    //        95%/5% training bias is not a world fact, revision note 1).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The closed-world refusal behavior of design 6.7 holds.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    // CEP:ID: DUALIS-a02
    pub const fn sealable_in_closed_world(self) -> bool {
        match self {
            // Events that only dynamic loading, eval, reflection, polyglot
            // subclassing, or dynamic FFI registration can raise.
            AssumptionKind::NoOverride
            | AssumptionKind::NoSubclass
            | AssumptionKind::ConstField
            | AssumptionKind::NoRedefine
            | AssumptionKind::NoNewHandler
            | AssumptionKind::VtableLayoutStable
            | AssumptionKind::NoNewUses => true,
            // Events that ordinary execution raises in every world mode:
            // first active use, shape transitions, capability changes, and
            // boot-time snapshot replacement.
            AssumptionKind::ClassInitialized
            | AssumptionKind::ShapeStable
            | AssumptionKind::CapabilityFamilyStable
            | AssumptionKind::BtiReconstruction => false,
        }
    }

    /// Whether the predicate depends on image state and must therefore be
    /// evaluated by the boot validation pass (design 6.5a).
    // CEP:WHAT Reports membership in the 6.5a boot-validated kind set.
    // CEP:WHY ClassInitialized, ConstField, ShapeStable, and
    //        BtiReconstruction predicates read post-load image state; the
    //        other kinds do not.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub const fn predicate_depends_on_image(self) -> bool {
        matches!(
            self,
            AssumptionKind::ClassInitialized
                | AssumptionKind::ConstField
                | AssumptionKind::ShapeStable
                | AssumptionKind::BtiReconstruction
        )
    }
}

/// The closed kind registry K: exactly the eleven design kinds.
#[derive(Debug, Clone)]
pub struct KindRegistry {
    kinds: [Option<AssumptionKind>; 11],
}

impl Default for KindRegistry {
    fn default() -> Self {
        Self::complete()
    }
}

impl KindRegistry {
    /// Builds the complete closed registry (invariant 1 by construction).
    // CEP:WHAT Constructs the registry holding all eleven kinds.
    // CEP:WHY Closure is a construction rule: the set is fixed here and
    //        every lookup outside it fails.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn complete() -> KindRegistry {
        KindRegistry {
            kinds: [
                Some(AssumptionKind::NoOverride),
                Some(AssumptionKind::NoSubclass),
                Some(AssumptionKind::ClassInitialized),
                Some(AssumptionKind::ConstField),
                Some(AssumptionKind::ShapeStable),
                Some(AssumptionKind::NoRedefine),
                Some(AssumptionKind::CapabilityFamilyStable),
                Some(AssumptionKind::NoNewHandler),
                Some(AssumptionKind::VtableLayoutStable),
                Some(AssumptionKind::NoNewUses),
                Some(AssumptionKind::BtiReconstruction),
            ],
        }
    }

    /// Resolves a kind key supplied by a build-time emitter.
    // CEP:WHAT Maps a registry key to its kind.
    // CEP:WHY Unknown keys must be refused so assumptions outside K cannot
    //        enter the ledger (design 6.4: build-time error).
    // CEP:STATUS complete
    // CEP:FAILURE None for a key outside K.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn kind_of(&self, key: u16) -> Option<AssumptionKind> {
        if (key as usize) < self.kinds.len() {
            self.kinds[key as usize]
        } else {
            None
        }
    }

    /// The number of kinds in the registry.
    // CEP:WHAT Reports the registry size.
    // CEP:WHY Tests verify closure against the fixed count eleven.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn len(&self) -> usize {
        self.kinds.iter().flatten().count()
    }

    /// Whether the registry is empty (never true for `complete`).
    // CEP:WHAT Reports emptiness.
    // CEP:WHY Clippy requires the companion of `len`.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn is_empty(&self) -> bool {
        self.kinds.iter().flatten().next().is_none()
    }
}

/// A half-open code range `[start, end)` of dependent AOT code, R(e).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CodeRange {
    /// First covered unit (byte or pc index, model-defined).
    pub start: u32,
    /// One past the last covered unit.
    pub end: u32,
}

/// Why an entry fired.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FiredCause {
    /// A runtime ledger event or epoch bump invalidated it.
    RuntimeEvent,
    /// The boot validation pass found the predicate false (6.5a).
    BootPredicate,
    /// Open-world re-qualification unsealed it (6.5b).
    Requalification,
}

/// Entry lifecycle (design 6.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryState {
    /// Registered and actionable.
    Active,
    /// Sealed at build time; zero runtime checks (invariant 3).
    Sealed,
    /// Unsealed by open-world boot re-qualification; sites are guarded.
    Unsealed,
    /// Fired: dependent ranges are invalidated and must not execute.
    Fired(FiredCause),
}

/// One ledger entry e = (kind, predicate ref, R(e), validation event, action)
/// (design 6.2 Definitions).
#[derive(Debug, Clone)]
pub struct LedgerEntry {
    /// Entry id; equals the insertion-order index.
    pub id: u32,
    /// Registry kind.
    pub kind: AssumptionKind,
    /// Subject the predicate talks about (class, field, shape, unit id).
    pub subject: u32,
    /// Derived from PGO training data; never sealable (design 6.4).
    pub profile_biased: bool,
    /// Optional predicate payload, for example the expected constant value
    /// of a `ConstField` entry.
    pub payload: Option<u64>,
    /// Dependent code ranges R(e).
    pub ranges: Vec<CodeRange>,
    /// Lifecycle state.
    pub state: EntryState,
}

impl LedgerEntry {
    /// The full sealing test: sealed state, closed world, and a
    /// closed-world-provable kind; profile-biased entries are excluded.
    // CEP:WHAT Decides whether the entry may execute with zero checks.
    // CEP:WHY Invariant 3 plus revision note 1: sealing is sound only for
    //        world facts under the world mode it was proven for.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    // CEP:ID: DUALIS-a03
    pub fn is_world_sealed(&self, world: WorldMode) -> bool {
        self.state == EntryState::Sealed
            && !self.profile_biased
            && world == WorldMode::Closed
            && self.kind.sealable_in_closed_world()
    }
}

/// One build-time assumption supplied by the AOT compiler emitter.
#[derive(Debug, Clone)]
pub struct Assumption {
    /// Registry key; must resolve through [`KindRegistry`].
    pub kind_key: u16,
    /// Subject the predicate talks about.
    pub subject: u32,
    /// True when the assumption came from PGO training data.
    pub profile_biased: bool,
    /// Optional predicate payload (for example the expected field value).
    pub payload: Option<u64>,
    /// Dependent code ranges R(e).
    pub ranges: Vec<CodeRange>,
}

/// Build-time ledger construction errors (design 6.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LedgerBuildError {
    /// The emitter supplied a kind key outside the closed registry K
    /// (invariant 1: unregistered assumption is a build error).
    UnregisteredAssumption { key: u16 },
    /// Sealing was requested for a profile-biased entry (revision note 1).
    ProfileBiasedSeal,
    /// A dependent range is empty or inverted.
    InvalidRange,
}

/// The runtime event stream (design 6.2 Domain).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeEvent {
    /// An override registration or redefine touched the target.
    OverrideRegistered { target: u32 },
    /// A subclass registration, eval, reflection, or polyglot subclass.
    SubclassRegistered { class: u32 },
    /// First active use of the class.
    ClassFirstActiveUse { class: u32 },
    /// A reflection write to the field.
    ReflectionFieldWrite { field: u32 },
    /// A shape transition.
    ShapeTransitioned { shape: u32 },
    /// A redefinition event for the unit.
    UnitRedefined { unit: u32 },
    /// GCT growth or attenuation affecting token identity.
    CapabilityChanged { family: u32 },
    /// A dynamic FFI handler registration.
    FfiHandlerRegistered { unit: u32 },
    /// A member addition changed vtable offsets.
    VtableLayoutChanged { layout: u32 },
    /// A new UGB load touched the type.
    UgbLoadTouchedType { ty: u32 },
    /// A BTI unserializable object was replaced (boot surgery path).
    BtiObjectReplaced { obj: u32 },
}

impl RuntimeEvent {
    /// The registry key of the kind this event validates.
    // CEP:WHAT Maps an event to its assumption-kind key.
    // CEP:WHY The per-kind index is keyed by (kind, subject); the event
    //        supplies both halves for the O(1) consult.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn kind_key(self) -> u16 {
        match self {
            RuntimeEvent::OverrideRegistered { .. } => AssumptionKind::NoOverride.kind_key(),
            RuntimeEvent::SubclassRegistered { .. } => AssumptionKind::NoSubclass.kind_key(),
            RuntimeEvent::ClassFirstActiveUse { .. } => {
                AssumptionKind::ClassInitialized.kind_key()
            }
            RuntimeEvent::ReflectionFieldWrite { .. } => AssumptionKind::ConstField.kind_key(),
            RuntimeEvent::ShapeTransitioned { .. } => AssumptionKind::ShapeStable.kind_key(),
            RuntimeEvent::UnitRedefined { .. } => AssumptionKind::NoRedefine.kind_key(),
            RuntimeEvent::CapabilityChanged { .. } => {
                AssumptionKind::CapabilityFamilyStable.kind_key()
            }
            RuntimeEvent::FfiHandlerRegistered { .. } => AssumptionKind::NoNewHandler.kind_key(),
            RuntimeEvent::VtableLayoutChanged { .. } => {
                AssumptionKind::VtableLayoutStable.kind_key()
            }
            RuntimeEvent::UgbLoadTouchedType { .. } => AssumptionKind::NoNewUses.kind_key(),
            RuntimeEvent::BtiObjectReplaced { .. } => AssumptionKind::BtiReconstruction.kind_key(),
        }
    }

    /// The subject the event touches.
    // CEP:WHAT Reports the event's subject id.
    // CEP:WHY Index lookup needs (kind, subject) pairs.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn subject(self) -> u32 {
        match self {
            RuntimeEvent::OverrideRegistered { target }
            | RuntimeEvent::SubclassRegistered { class: target }
            | RuntimeEvent::ClassFirstActiveUse { class: target }
            | RuntimeEvent::ReflectionFieldWrite { field: target }
            | RuntimeEvent::ShapeTransitioned { shape: target }
            | RuntimeEvent::UnitRedefined { unit: target }
            | RuntimeEvent::CapabilityChanged { family: target }
            | RuntimeEvent::FfiHandlerRegistered { unit: target }
            | RuntimeEvent::VtableLayoutChanged { layout: target }
            | RuntimeEvent::UgbLoadTouchedType { ty: target }
            | RuntimeEvent::BtiObjectReplaced { obj: target } => target,
        }
    }

    /// The epoch family the event bumps, if the kind is cheaply checkable.
    // CEP:WHAT Reports the violated epoch family of the event.
    // CEP:WHY Violation equals bump for inline-guard kinds (design 6.4).
    // CEP:STATUS complete
    // CEP:FAILURE None for ledger-event kinds.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn epoch_family(self) -> Option<EpochFamily> {
        match self {
            RuntimeEvent::OverrideRegistered { .. } | RuntimeEvent::SubclassRegistered { .. } => {
                Some(EpochFamily::ClassHierarchy)
            }
            RuntimeEvent::ShapeTransitioned { .. } => Some(EpochFamily::Shape),
            RuntimeEvent::CapabilityChanged { .. } => Some(EpochFamily::Capability),
            RuntimeEvent::VtableLayoutChanged { .. } => Some(EpochFamily::Layout),
            _ => None,
        }
    }
}

/// Re-compiled-range priority (design 6.5: boot invalidations run at
/// maximal priority before first execution).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Priority {
    /// Boot validation and re-qualification work.
    Max,
    /// Runtime violations queue through the tiered cost-benefit model.
    Normal,
}

/// The region deopt hand-off: ranges whose execution must divert to the
/// interpreter with a valid T0 continuation (design 6.7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeoptPlan {
    /// Invalidated dependent ranges.
    pub ranges: Vec<CodeRange>,
    /// The recompilation request queued for the tiered system.
    pub recompile: RecompileRequest,
}

/// One recompilation queue item consumed by the tiered system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecompileRequest {
    /// Ranges to recompile.
    pub ranges: Vec<CodeRange>,
    /// Queue priority.
    pub priority: Priority,
    /// True when the recompiled body must carry inline guards.
    pub with_guards: bool,
}

/// The effect of one runtime event on the ledger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LedgerEffect {
    /// No dependent entries; O(1) index miss.
    None,
    /// An inline-guard kind fired: the family epoch was bumped and
    /// dependent ranges are invalidated.
    EpochBumped {
        /// The bumped family.
        family: EpochFamily,
        /// Epoch before the bump.
        old: u64,
        /// Epoch after the bump.
        new: u64,
        /// Fired entry ids.
        fired: Vec<u32>,
        /// The deopt hand-off for the fired ranges.
        deopt: DeoptPlan,
    },
    /// A ledger-event kind fired: dependent ranges are invalidated before
    /// any dependent code runs (invariant 2).
    Invalidated {
        /// Fired entry ids.
        fired: Vec<u32>,
        /// The deopt hand-off for the fired ranges.
        deopt: DeoptPlan,
    },
}

/// The Speculation Ledger with per-kind indexes and entry states.
#[derive(Debug, Clone, Default)]
pub struct SpeculationLedger {
    entries: Vec<LedgerEntry>,
    index: BTreeMap<(u16, u32), Vec<u32>>,
}

impl SpeculationLedger {
    /// Builds the ledger from template entries, building the index and
    /// rejecting duplicate ids.
    // CEP:WHAT Constructs the ledger and its per-kind index.
    // CEP:WHY Boot loads the read-only image template into this RW shadow
    //        table (design 6.3 ledger residency); fired state lives only
    //        here, never in the image section.
    // CEP:STATUS complete
    // CEP:FAILURE Duplicate or out-of-order entry ids are refused.
    // CEP:ASSUMES Template entry ids equal their vector position.
    // CEP:COST O(|entries| log |entries|).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn from_entries(entries: Vec<LedgerEntry>) -> Result<SpeculationLedger, LedgerBuildError> {
        let mut index = BTreeMap::new();
        for (pos, entry) in entries.iter().enumerate() {
            if entry.id as usize != pos {
                return Err(LedgerBuildError::InvalidRange);
            }
            index
                .entry((entry.kind.kind_key(), entry.subject))
                .or_insert_with(Vec::new)
                .push(entry.id);
        }
        Ok(SpeculationLedger { entries, index })
    }

    /// The entry with the given id, if present.
    // CEP:WHAT Resolves one entry by id.
    // CEP:WHY Dispatch and tests read entry state individually.
    // CEP:STATUS complete
    // CEP:FAILURE None for an unknown id.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn entry(&self, id: u32) -> Option<&LedgerEntry> {
        self.entries.get(id as usize)
    }

    /// The number of entries.
    // CEP:WHAT Reports the ledger size.
    // CEP:WHY Cost model 6.9 charges O(ledger entries) per boot pass.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the ledger holds no entries.
    // CEP:WHAT Reports emptiness.
    // CEP:WHY Clippy requires the companion of `len`.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The lifecycle state of one entry.
    // CEP:WHAT Reads an entry state.
    // CEP:WHY Guarded dispatch consults fired state per site.
    // CEP:STATUS complete
    // CEP:FAILURE None for an unknown id.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn state_of(&self, id: u32) -> Option<EntryState> {
        self.entries.get(id as usize).map(|e| e.state)
    }

    /// Iterates all entries in id order.
    // CEP:WHAT Enumerates entries.
    // CEP:WHY Site planning and boot validation walk the whole ledger.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1) to create the iterator.
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn iter(&self) -> impl Iterator<Item = &LedgerEntry> {
        self.entries.iter()
    }

    /// Seals an entry at build time (design 6.4 sealing test).
    // CEP:WHAT Marks an entry world-sealed for the closed-world proof.
    // CEP:WHY Sealed assumptions emit zero checks (invariant 3), but only
    //        world facts proven for the closed world may take that path;
    //        profile-biased entries are refused (revision note 1).
    // CEP:STATUS complete
    // CEP:FAILURE Refuses unknown ids, already-fired entries, and
    //        profile-biased entries with `ProfileBiasedSeal`.
    // CEP:ASSUMES Called at build time before the image is serialized.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    // CEP:ID: DUALIS-a05
    pub fn seal(&mut self, id: u32) -> Result<(), LedgerBuildError> {
        let entry = self
            .entries
            .get_mut(id as usize)
            .ok_or(LedgerBuildError::InvalidRange)?;
        if entry.profile_biased {
            return Err(LedgerBuildError::ProfileBiasedSeal);
        }
        if entry.state != EntryState::Active {
            return Err(LedgerBuildError::InvalidRange);
        }
        entry.state = EntryState::Sealed;
        Ok(())
    }

    /// Handles one runtime event: consults the per-kind index, fires the
    /// dependent entries, bumps the family epoch for inline-guard kinds,
    /// and produces the deopt hand-off (design 6.4 runtime treatment).
    // CEP:WHAT Applies one event of the runtime event stream.
    // CEP:WHY Violation handling must be O(|R(e)|) plus deopt scope, never
    //        O(total entries): the index lookup touches only dependents.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; unknown (kind, subject) pairs yield
    //        `LedgerEffect::None`.
    // CEP:ASSUMES Entry ids equal insertion-order indexes.
    // CEP:COST O(log |index|) + O(dependent entries).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    // CEP:ID: DUALIS-a06
    pub fn on_event(&mut self, event: RuntimeEvent, epochs: &mut EpochTable) -> LedgerEffect {
        let key = (event.kind_key(), event.subject());
        let Some(dependents) = self.index.get(&key).cloned() else {
            return LedgerEffect::None;
        };
        let mut fired = Vec::new();
        let mut ranges = Vec::new();
        for id in dependents {
            let Some(entry) = self.entries.get_mut(id as usize) else {
                continue;
            };
            if entry.state == EntryState::Fired(FiredCause::RuntimeEvent) {
                continue;
            }
            entry.state = EntryState::Fired(FiredCause::RuntimeEvent);
            ranges.extend(entry.ranges.iter().copied());
            fired.push(id);
        }
        if fired.is_empty() {
            return LedgerEffect::None;
        }
        let recompile = RecompileRequest {
            with_guards: true,
            priority: Priority::Normal,
            ranges: ranges.clone(),
        };
        let deopt = DeoptPlan { ranges, recompile };
        if let Some(family) = event.epoch_family() {
            let (old, new) = epochs.bump(family);
            LedgerEffect::EpochBumped {
                family,
                old,
                new,
                fired,
                deopt,
            }
        } else {
            LedgerEffect::Invalidated { fired, deopt }
        }
    }
}

/// Build-time ledger constructor with registry-closure enforcement.
#[derive(Debug, Clone)]
pub struct LedgerBuilder {
    registry: KindRegistry,
    entries: Vec<LedgerEntry>,
}

impl Default for LedgerBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl LedgerBuilder {
    /// Starts a builder over the complete closed registry.
    // CEP:WHAT Constructs an empty ledger builder.
    // CEP:WHY Emitters start from the closed registry; no other starting
    //        point exists, so closure cannot be bypassed.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn new() -> LedgerBuilder {
        LedgerBuilder {
            registry: KindRegistry::complete(),
            entries: Vec::new(),
        }
    }

    /// Adds one assumption; the kind key must resolve in the closed
    /// registry K, all ranges must be non-empty, and ids are sequential.
    // CEP:WHAT Validates and appends one ledger entry.
    // CEP:WHY Invariant 1 is a construction rule: the AOT compiler refuses
    //        assumptions outside K here, at build time.
    // CEP:STATUS complete
    // CEP:FAILURE `UnregisteredAssumption` for a key outside K,
    //        `InvalidRange` for an empty or inverted range.
    // CEP:ASSUMES The emitter derives kind keys from the design 6.4 table.
    // CEP:COST O(ranges).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    // CEP:ID: DUALIS-a04
    pub fn add(&mut self, assumption: Assumption) -> Result<u32, LedgerBuildError> {
        let Some(kind) = self.registry.kind_of(assumption.kind_key) else {
            return Err(LedgerBuildError::UnregisteredAssumption {
                key: assumption.kind_key,
            });
        };
        for range in &assumption.ranges {
            if range.start >= range.end {
                return Err(LedgerBuildError::InvalidRange);
            }
        }
        let id = self.entries.len() as u32;
        let state = if assumption.profile_biased {
            EntryState::Active
        } else {
            EntryState::Active
        };
        self.entries.push(LedgerEntry {
            id,
            kind,
            subject: assumption.subject,
            profile_biased: assumption.profile_biased,
            payload: assumption.payload,
            ranges: assumption.ranges,
            state,
        });
        Ok(id)
    }

    /// Freezes the ledger and builds its per-kind index.
    // CEP:WHAT Finishes construction.
    // CEP:WHY The index exists from build time so the first runtime event
    //        already consults O(dependents).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; ids are sequential by construction.
    // CEP:ASSUMES None.
    // CEP:COST O(|entries| log |entries|).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn build(self) -> SpeculationLedger {
        self.build_result()
            .expect("builder-produced ids are sequential; construction cannot fail")
    }

    /// The checked form of `build` for callers that prefer errors.
    // CEP:WHAT Finishes construction with an explicit error path.
    // CEP:WHY The image loader path reuses the checked constructor.
    // CEP:STATUS complete
    // CEP:FAILURE Duplicate ids or index failures surface as errors.
    // CEP:ASSUMES None.
    // CEP:COST O(|entries| log |entries|).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn build_result(self) -> Result<SpeculationLedger, LedgerBuildError> {
        SpeculationLedger::from_entries(self.entries)
    }
}

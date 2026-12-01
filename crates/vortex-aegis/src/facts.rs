// CEP:FILE crates/vortex-aegis/src/facts.rs
// CEP:WHAT The fact lattice: the short table of must- and profile-strength
//        facts with named producers (design 6.3), their validity scopes
//        (graph version, profile version, lease generation set), and the
//        version-currency check that invalidates proofs (invariant 2).
// CEP:WHY Every proof is a conjunction of facts; scope validity is what
//        makes a proof usable only inside the world its producers saw.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Malformed ranges panic at insertion (documented invariant
//        panic); scope currency returns a typed verdict, never a guess.
// CEP:ASSUMES Node ids in facts refer to the graph version named by the
//        fact's scope (addressability only, never re-derivation).
// CEP:COST O(|facts|) per collection; O(scopes) per currency check.
// CEP:EVIDENCE cargo test -p vortex-aegis
//! Fact sources, strengths, scopes, and validity (design 6.3, invariant 2).

use std::collections::BTreeMap;

use vortex_ir::{NodeId, Type};

use crate::lease::RevocationMap;

/// Fact strength (design 6.2 Definitions).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strength {
    /// Holds on all states in scope (named must-fact producer).
    Must,
    /// Held on observed states (profile producer; speculative class only).
    Profile,
}

/// The declarative facts of design 6.3.
///
/// Every variant names its producer in its documentation; node ids are
/// addressability references into the graph version named by the scope.
#[derive(Debug, Clone, PartialEq)]
pub enum Fact {
    /// Induction-variable range `[lo, hi]` (IV analysis, catalogue 100).
    /// `monotone_up` records proved slope monotonicity (catalogue 104/105);
    /// `from_iteration` is the first iteration the range holds on (peeling,
    /// catalogue 96/97).
    IvRange {
        /// The induction variable node.
        var: NodeId,
        /// Inclusive lower bound.
        lo: i64,
        /// Inclusive upper bound.
        hi: i64,
        /// Proved monotone increase (widening discipline).
        monotone_up: bool,
        /// First iteration the range holds on.
        from_iteration: u64,
    },
    /// Value range from constrained new-values along branches.
    ValueRange {
        /// The value node.
        value: NodeId,
        /// Inclusive lower bound.
        lo: i64,
        /// Inclusive upper bound.
        hi: i64,
    },
    /// GVN congruence over the reference value: `a` and `b` are the same
    /// object identity (GVN product, never an alias-analysis claim).
    RefIdentity {
        /// First reference node.
        a: NodeId,
        /// Second reference node (same value number).
        b: NodeId,
    },
    /// Constant-length allocation (allocation site with constant size).
    /// `escaping` records that the object escapes; the constant still holds
    /// because the type system forbids stores to length header words.
    /// `ffi_pinned` objects are excluded from this proof (CAMT pinning).
    ConstLength {
        /// The allocation-result node.
        object: NodeId,
        /// The compile-time constant length.
        length: i64,
        /// Whether the object escapes its region.
        escaping: bool,
        /// Whether the object is an FFI-pinned type (excluded from proofs).
        ffi_pinned: bool,
    },
    /// One speculative dominating test `len(object) == len0` per
    /// (loop, object) family; other length facts in the guarded region
    /// cache against `len0` (design 6.3 guarded length-reload row).
    LengthGuarded {
        /// The guarded object.
        object: NodeId,
        /// The guard node performing the test.
        guard: NodeId,
        /// The length the guard tested.
        len0: i64,
    },
    /// A dominating earlier bounds check on the same reference value number
    /// (dominance, not post-dominance, is the required relation). The
    /// earlier check covered indexes `[0, covered_hi]` on that object, so
    /// any later access whose index range fits under `covered_hi` is
    /// discharged by it.
    DominatingBounds {
        /// The object the earlier check covered.
        object: NodeId,
        /// The earlier check site.
        site: NodeId,
        /// Highest index the earlier check covered.
        covered_hi: i64,
    },
    /// A dominating successful dereference (prior load) of the reference.
    DominatingDeref {
        /// The dereferenced reference.
        reference: NodeId,
        /// The dominating load site.
        site: NodeId,
    },
    /// Allocation freshness: the node is an allocation result, hence
    /// non-null by construction.
    Allocated {
        /// The allocation-result node.
        object: NodeId,
    },
    /// Non-nullness from constrained new-values along branches.
    RefinedNonNull {
        /// The reference proven non-null.
        reference: NodeId,
    },
    /// Refined type of a value (constrained new-values + class-hierarchy
    /// facts, catalogue 120 machinery).
    RefinedType {
        /// The value node.
        value: NodeId,
        /// The refined type.
        ty: Type,
    },
    /// Capability grant: family, generation set, permission set, and the
    /// offset extent the grant covers (Capability System document 6.3/6.5).
    CapGrant {
        /// Capability family.
        family: u64,
        /// Generation set the grant names.
        generations: Vec<u64>,
        /// Permission mask of the grant.
        permissions: u64,
        /// Inclusive offset extent the grant covers.
        extent_lo: i64,
        /// Inclusive offset extent the grant covers.
        extent_hi: i64,
    },
    /// Region-entry admission (round-2 fix 8): at leased-region entry the
    /// token value actually present was validated once: lookup, generation
    /// in the lease set, permissions cover the check requirements.
    CapAdmission {
        /// Capability family.
        family: u64,
        /// The admitted token value (GVN-identified with the check operand).
        token: NodeId,
        /// Generation set the admission validated.
        generations: Vec<u64>,
        /// Permission mask the admission validated.
        permissions: u64,
    },
    /// Profile absence of failure at one check site (T0/T1/T2 counters);
    /// speculative class only.
    ProfileNoFailure {
        /// The observed check site.
        site: NodeId,
        /// Observation count backing the profile claim.
        observations: u64,
    },
    /// Profile shows no mid-region capability mutation on the family; the
    /// unleased policy may reduce checks to generation+permission guards.
    ProfileNoMidRegionMutation {
        /// Capability family.
        family: u64,
    },
    /// Result of the static no-attenuation precondition (6.5 item 3): the
    /// region contains no capability-mutating operation on the family.
    NoAttenuation {
        /// Capability family.
        family: u64,
    },
    /// Profile-observed length of an object family; the `len0` of a guarded
    /// length-reload plan.
    ProfileObservedLength {
        /// The observed object.
        object: NodeId,
        /// The observed length value.
        len0: i64,
        /// Observation count backing the claim.
        observations: u64,
    },
}

impl Fact {
    /// The capability family a fact is about, when it has one.
    // CEP:WHAT Reports the fact's capability family.
    // CEP:WHY Lease-scope validity applies per family.
    // CEP:STATUS complete
    // CEP:FAILURE None for facts without a family.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn cap_family(&self) -> Option<u64> {
        match self {
            Fact::CapGrant { family, .. }
            | Fact::CapAdmission { family, .. }
            | Fact::ProfileNoMidRegionMutation { family }
            | Fact::NoAttenuation { family } => Some(*family),
            _ => None,
        }
    }
}

/// The validity scope of a fact or a proof (invariant 2).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FactScope {
    /// Graph version the fact was produced for (DICE version discipline).
    pub graph_version: u64,
    /// Profile version the fact was produced for.
    pub profile_version: u64,
    /// Lease generation set the fact was proven under (family -> generation).
    pub lease_generations: BTreeMap<u64, u64>,
}

/// One fact with its strength and scope.
#[derive(Debug, Clone, PartialEq)]
pub struct FactEntry {
    /// The fact.
    pub fact: Fact,
    /// The strength of its producer.
    pub strength: Strength,
    /// The validity scope.
    pub scope: FactScope,
}

/// The current version state proofs are checked against (DICE pinning).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurrentVersions {
    /// Current graph version.
    pub graph_version: u64,
    /// Current profile version.
    pub profile_version: u64,
}

/// The fact table: facts in insertion order, scanned deterministically.
#[derive(Debug, Default)]
pub struct FactTable {
    entries: Vec<FactEntry>,
}

impl FactTable {
    /// An empty table.
    // CEP:WHAT Creates an empty fact table.
    // CEP:WHY Analyses and tests start from an empty table.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn new() -> FactTable {
        FactTable {
            entries: Vec::new(),
        }
    }

    /// Appends one fact with strength and scope.
    ///
    /// Panics when a range fact has `lo > hi`: an inverted range is a
    /// producer bug, not a recoverable condition (documented invariant
    /// panic; design Constraints require explicit, well-formed ranges).
    // CEP:WHAT Appends one fact entry.
    // CEP:WHY The table is the single fact store the solver reads.
    // CEP:STATUS complete
    // CEP:FAILURE Panics on an inverted IvRange or ValueRange (documented
    //        invariant panic).
    // CEP:ASSUMES The fact's node ids belong to its scope's graph version.
    // CEP:COST O(1) amortized.
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn add(&mut self, fact: Fact, strength: Strength, scope: FactScope) {
        match &fact {
            Fact::IvRange { lo, hi, .. } | Fact::ValueRange { lo, hi, .. } if lo > hi => {
                panic!("aegis invariant: range fact has lo {lo} > hi {hi}");
            }
            _ => {
                // Only range facts carry an append-time invariant.
            }
        }
        self.entries.push(FactEntry {
            fact,
            strength,
            scope,
        });
    }

    /// All facts about one node id, in insertion order.
    // CEP:WHAT Collects facts referencing one node.
    // CEP:WHY Solvers gather the conjunction candidates per operand.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(|facts|).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    // CEP:ID: AEGIS-a03
    pub fn facts_for(&self, node: NodeId) -> Vec<&FactEntry> {
        let mut out = Vec::new();
        for entry in &self.entries {
            if fact_references(entry.fact.clone(), node) {
                out.push(entry);
            }
        }
        out
    }

    /// All facts of one capability family, in insertion order.
    // CEP:WHAT Collects facts about one capability family.
    // CEP:WHY Capability solving gathers grant, admission, and precondition
    //        facts per family.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(|facts|).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn facts_for_family(&self, family: u64) -> Vec<&FactEntry> {
        let mut out = Vec::new();
        for entry in &self.entries {
            if entry.fact.cap_family() == Some(family) {
                out.push(entry);
            }
        }
        out
    }

    /// Every entry, in insertion order.
    // CEP:WHAT Enumerates all fact entries.
    // CEP:WHY Auditors and tests walk the whole table.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1) to create the iterator.
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn iter(&self) -> impl Iterator<Item = &FactEntry> {
        self.entries.iter()
    }

    /// Number of facts.
    // CEP:WHAT Reports the table size.
    // CEP:WHY Tests and stats read the size.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the table is empty.
    // CEP:WHAT Reports emptiness.
    // CEP:WHY Clippy requires an explicit negation of len.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Whether a fact references `node` in any operand position.
// CEP:WHAT Tests operand membership of one node in a fact.
// CEP:WHY facts_for needs the operand projection of every variant.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
// CEP:ID: AEGIS-a27
fn fact_references(fact: Fact, node: NodeId) -> bool {
    match fact {
        Fact::IvRange { var, .. } | Fact::ValueRange { value: var, .. } => var == node,
        Fact::RefIdentity { a, b } => a == node || b == node,
        Fact::ConstLength { object, .. }
        | Fact::LengthGuarded { object, .. }
        | Fact::DominatingBounds { object, .. }
        | Fact::DominatingDeref {
            reference: object, ..
        }
        | Fact::Allocated { object }
        | Fact::RefinedNonNull {
            reference: object, ..
        }
        | Fact::RefinedType { value: object, .. }
        | Fact::ProfileObservedLength { object, .. } => object == node,
        Fact::ProfileNoFailure { site, .. } => site == node,
        Fact::CapAdmission { token, .. } => token == node,
        Fact::CapGrant { .. }
        | Fact::ProfileNoMidRegionMutation { .. }
        | Fact::NoAttenuation { .. } => false,
    }
}

/// Whether one scope is still current (invariant 2).
///
/// A scope is current when its graph version equals the current one, its
/// profile version matches for profile-strength facts, and every pinned
/// lease generation is still covered by an unpoisoned lease. DICE version
/// bumps and lease poisoning therefore invalidate the proofs that pin them.
// CEP:WHAT Decides scope currency against current versions and leases.
// CEP:WHY Invariant 2: a proof is invalid outside its facts' scopes.
// CEP:STATUS complete
// CEP:FAILURE Returns a typed verdict; never silently current.
// CEP:ASSUMES None.
// CEP:COST O(pinned leases).
// CEP:EVIDENCE cargo test -p vortex-aegis
// CEP:ID: AEGIS-a04
pub fn scope_current(
    strength: Strength,
    scope: &FactScope,
    cur: &CurrentVersions,
    leases: &RevocationMap,
) -> bool {
    if scope.graph_version != cur.graph_version {
        return false;
    }
    if strength == Strength::Profile && scope.profile_version != cur.profile_version {
        return false;
    }
    for (family, gen) in &scope.lease_generations {
        let Some(lease) = leases.lease_covering(*family) else {
            return false;
        };
        if lease.poisoned || !lease.generations.contains(gen) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Inverted ranges panic at insertion.
    // CEP:WHAT Exercises the documented range panic.
    // CEP:WHY Malformed producer output must fail loudly.
    // CEP:STATUS complete
    // CEP:FAILURE The panic is the expected outcome.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    #[test]
    #[should_panic(expected = "range fact has lo")]
    fn inverted_range_panics() {
        let mut table = FactTable::new();
        table.add(
            Fact::IvRange {
                var: NodeId(1),
                lo: 5,
                hi: 2,
                monotone_up: true,
                from_iteration: 0,
            },
            Strength::Must,
            FactScope::default(),
        );
    }
}

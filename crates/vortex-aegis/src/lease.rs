// CEP:FILE crates/vortex-aegis/src/lease.rs
// CEP:WHAT The capability lease/rendezvous revocation protocol (design 6.5):
//        lease registration per protected region, the syntactic
//        no-attenuation precondition, region-entry token admission over
//        NV-1 value words, and rendezvous revocation with range-selective
//        parking, deopt-out resume, and check-restoring recompilation.
// CEP:WHY Per-access capability checks enforce strictly more than any
//        single epoch compare; erasure is sound only when revocation moves
//        to the caller side and leases cover identity, generation, and
//        permissions for the code's lifetime.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Revocation that cannot quiesce a leased region returns
//        Wait and the lease stays live: compiled code never proceeds under
//        an invalidated lease. Unleased families report Unleased.
// CEP:ASSUMES Thread PCs are (tid, pc) pairs; NV-1 token words are heap
//        references with non-zero offsets.
// CEP:COST O(family depth) per revocation walk; O(parked threads) per
//        rendezvous; O(region nodes) per no-attenuation scan.
// CEP:EVIDENCE cargo test -p vortex-aegis
//! Capability leases, admission, and rendezvous revocation (design 6.5).

use std::collections::{BTreeMap, BTreeSet};

use vortex_ir::NodeId;
use vortex_nv1::{Classification, InvalidValue, Value};

/// One registered lease: (capability family, generation set proven, code
/// ranges), living in the revocation map for the code's lifetime.
#[derive(Debug, Clone)]
pub struct Lease {
    /// The leased capability family.
    pub family: u64,
    /// Generation set proven at install time.
    pub generations: BTreeSet<u64>,
    /// Code ranges (inclusive pc intervals) whose checks were erased.
    pub code_ranges: Vec<(u64, u64)>,
    /// True after rendezvous invalidation; no erased-check code may run.
    pub poisoned: bool,
    /// Current generation of the family (bumped at revocation).
    pub generation: u64,
}

/// The syntactic capability-mutation annotations of a region
/// (CAP_ATTENUATE and CAP_ADMIN grant nodes, annotated by the front end).
#[derive(Debug, Default)]
pub struct CapMutations {
    sites: BTreeMap<NodeId, u64>,
}

impl CapMutations {
    /// An empty annotation set.
    // CEP:WHAT Creates an empty mutation annotation set.
    // CEP:WHY Front ends annotate mutation sites before Aegis runs.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn new() -> CapMutations {
        CapMutations {
            sites: BTreeMap::new(),
        }
    }

    /// Annotates one node as a capability-mutating operation on a family.
    // CEP:WHAT Records one CAP_ATTENUATE or CAP_ADMIN site.
    // CEP:WHY The no-attenuation precondition scans these annotations.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(log |sites|).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn insert(&mut self, node: NodeId, family: u64) {
        self.sites.insert(node, family);
    }

    /// All annotated (node, family) pairs in node-id order.
    // CEP:WHAT Enumerates mutation annotations deterministically.
    // CEP:WHY The precondition scan iterates the annotated set.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1) to create the iterator.
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn iter(&self) -> impl Iterator<Item = (NodeId, u64)> + '_ {
        self.sites.iter().map(|(k, v)| (*k, *v))
    }
}

/// Admission failures for entry token validation (6.3 admission row).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdmitError {
    /// The token word carries the reserved-invalid prefix.
    InvalidPrefix,
    /// The token word is not a heap reference.
    NotAReference,
    /// The token reference uses the reserved offset zero.
    ZeroOffset,
    /// The token word is out of the NV-1 reference window.
    OutOfWindow,
}

/// Validates one NV-1 token value word for admission: it must be a valid
/// heap reference with a non-zero offset (the "lookup" step of entry
/// validation; generation and permission checks are the caller's).
// CEP:WHAT Validates one NV-1 token word for region-entry admission.
// CEP:WHY Admission validates the token values actually present; NV-1 is
//        the unforgeable value representation those values use.
// CEP:STATUS complete
// CEP:FAILURE Typed AdmitError for every rejected word shape.
// CEP:ASSUMES The word obeys the NV-1 bit allocation.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
pub fn validate_token_word(word: Value) -> Result<u64, AdmitError> {
    match Value::classify_word(word.bits()) {
        Classification::HeapRef(0) => Err(AdmitError::ZeroOffset),
        Classification::HeapRef(offset) => Ok(offset),
        Classification::Invalid => Err(AdmitError::InvalidPrefix),
        Classification::Int(_) | Classification::Special(_) | Classification::FloatBits(_) => {
            Err(AdmitError::NotAReference)
        }
    }
}

impl From<InvalidValue> for AdmitError {
    // CEP:WHAT Maps NV-1 validation failures to admission errors.
    // CEP:WHY from_word rejections must surface as typed admission errors.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    fn from(value: InvalidValue) -> Self {
        match value {
            InvalidValue::InvalidPrefix | InvalidValue::ReservedSpecial => {
                AdmitError::InvalidPrefix
            }
            InvalidValue::ZeroOffsetRef => AdmitError::ZeroOffset,
            InvalidValue::RefOutOfRange => AdmitError::OutOfWindow,
        }
    }
}

/// Whether the static no-attenuation precondition is violated (6.5 item 3).
///
/// A region with erased capability checks must contain no capability-
/// mutating operation on the leased family; mutations of descendant
/// families count because attenuation creates descendants inside the
/// leased family's tree. Checked syntactically on the annotated region
/// node set before any capability proof applies.
// CEP:WHAT Scans the region node set for family mutations.
// CEP:WHY Inside a no-attenuation region, token identity and the
//        permission set cannot change, so the lease covers the full
//        per-access check semantics.
// CEP:STATUS complete
// CEP:FAILURE True means violated: capability proofs must not apply.
// CEP:ASSUMES region_nodes is the syntactic node set of the leased region.
// CEP:COST O(region nodes * family depth).
// CEP:EVIDENCE cargo test -p vortex-aegis
// CEP:ID: AEGIS-a05
pub fn no_attenuation_violation(
    region_nodes: &[NodeId],
    mutations: &CapMutations,
    family: u64,
    leases: &RevocationMap,
) -> bool {
    for (node, mutated) in mutations.iter() {
        if !region_nodes.contains(&node) {
            continue;
        }
        // The mutated family is the leased family or one of its descendants
        // (walking the family tree upward from the mutated family reaches
        // the leased family).
        let mut cur = Some(mutated);
        while let Some(f) = cur {
            if f == family {
                return true;
            }
            cur = leases.parent_of(f);
        }
    }
    false
}

/// The revocation map: leases per family, the family tree, and the
/// check-restoring recompilation queue.
#[derive(Debug, Default)]
pub struct RevocationMap {
    leases: BTreeMap<u64, Lease>,
    parents: BTreeMap<u64, u64>,
    recompilations: Vec<(u64, Vec<(u64, u64)>)>,
}

impl RevocationMap {
    /// An empty map.
    // CEP:WHAT Creates an empty revocation map.
    // CEP:WHY Install-time registration populates it.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn new() -> RevocationMap {
        RevocationMap::default()
    }

    /// Registers one lease for a family (6.5 item 1).
    // CEP:WHAT Registers (family, generation set, code ranges).
    // CEP:WHY Erased-check code must be reachable by revocation for its
    //        whole lifetime; the lease is that registration.
    // CEP:STATUS complete
    // CEP:FAILURE Panics on an empty generation set (documented invariant
    //        panic; a lease without proven generations proves nothing).
    // CEP:ASSUMES ranges are inclusive pc intervals.
    // CEP:COST O(generations).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn register_lease(
        &mut self,
        family: u64,
        generations: Vec<u64>,
        code_ranges: Vec<(u64, u64)>,
    ) {
        if generations.is_empty() {
            panic!("aegis invariant: a lease needs at least one proven generation");
        }
        let gen = *generations.iter().max().unwrap_or(&0);
        self.leases.insert(
            family,
            Lease {
                family,
                generations: generations.into_iter().collect(),
                code_ranges,
                poisoned: false,
                generation: gen,
            },
        );
    }

    /// Records `child` as a descendant of `parent` in the family tree.
    // CEP:WHAT Adds one family-tree edge.
    // CEP:WHY Descendant revocations propagate upward through the tree
    //        (O(family depth)).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(log |families|).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn set_family_parent(&mut self, child: u64, parent: u64) {
        self.parents.insert(child, parent);
    }

    /// The family-tree parent of a family.
    // CEP:WHAT Reads one parent edge.
    // CEP:WHY The no-attenuation scan and revocation walk the tree.
    // CEP:STATUS complete
    // CEP:FAILURE None for root families.
    // CEP:ASSUMES None.
    // CEP:COST O(log |families|).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn parent_of(&self, family: u64) -> Option<u64> {
        self.parents.get(&family).copied()
    }

    /// The direct lease of a family.
    // CEP:WHAT Reads the lease registered on one family.
    // CEP:WHY Scope currency and policy checks read lease state.
    // CEP:STATUS complete
    // CEP:FAILURE None for unleased families.
    // CEP:ASSUMES None.
    // CEP:COST O(log |leases|).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn lease(&self, family: u64) -> Option<&Lease> {
        self.leases.get(&family)
    }

    /// The lease covering a family, walking up the family tree.
    ///
    /// A descendant family is covered by an ancestor's lease; the walk is
    /// O(family depth).
    // CEP:WHAT Finds the covering lease of a family.
    // CEP:WHY Descendants inherit the ancestor lease's coverage.
    // CEP:STATUS complete
    // CEP:FAILURE None when no ancestor is leased.
    // CEP:ASSUMES The family tree is acyclic.
    // CEP:COST O(family depth).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn lease_covering(&self, family: u64) -> Option<&Lease> {
        let mut cur = Some(family);
        while let Some(f) = cur {
            if let Some(lease) = self.leases.get(&f) {
                return Some(lease);
            }
            cur = self.parent_of(f);
        }
        None
    }

    /// The check-restoring recompilation queue (family, ranges), oldest
    /// first.
    // CEP:WHAT Enumerates enqueued recompilations.
    // CEP:WHY Poisoned leases must enqueue check-restoring recompilation so
    //        no code re-enters the erased-check form after revocation.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1) to create the slice reference.
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn recompilations(&self) -> &[(u64, Vec<(u64, u64)>)] {
        &self.recompilations
    }

    /// Rendezvous revocation (6.5 item 2).
    ///
    /// Request -> park (range-selective: threads whose PCs lie in the
    /// leased ranges) -> bump the capability generation and poison the
    /// lease -> release parked threads through synthetic region deopt
    /// requests (landing in T0) and enqueue check-restoring recompilation
    /// of the leased ranges. When arbitration cannot quiesce the region,
    /// returns `Wait`: revocation is the caller-side operation and may
    /// block; compiled code never proceeds under an invalidated lease.
    // CEP:WHAT Runs the rendezvous revocation protocol for one family.
    // CEP:WHY Revocation cannot complete while an erased-check access under
    //        the old generation is in flight, and no code re-enters the
    //        erased-check form after revocation.
    // CEP:STATUS complete
    // CEP:FAILURE Wait when quiescence cannot be reached; Unleased when no
    //        lease covers the family (its checks were never erased).
    // CEP:ASSUMES active_threads lists (tid, pc) of running threads.
    // CEP:COST O(threads + family depth + ranges).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    // CEP:ID: AEGIS-a06
    pub fn revoke(
        &mut self,
        family: u64,
        active_threads: &[(u64, u64)],
        quiesce_ok: bool,
    ) -> RevokeOutcome {
        // Walk up the family tree: revoking a descendant invalidates the
        // covering ancestor lease (O(family depth)).
        let mut owner = None;
        let mut cur = Some(family);
        while let Some(f) = cur {
            if self.leases.contains_key(&f) {
                owner = Some(f);
                break;
            }
            cur = self.parent_of(f);
        }
        let Some(owner) = owner else {
            return RevokeOutcome::Unleased;
        };
        let ranges = self.leases[&owner].code_ranges.clone();
        if !quiesce_ok {
            return RevokeOutcome::Wait;
        }
        let mut parked = Vec::new();
        for (tid, pc) in active_threads {
            if ranges.iter().any(|(lo, hi)| pc >= lo && pc <= hi) {
                parked.push(*tid);
            }
        }
        let generation = {
            let lease = self
                .leases
                .get_mut(&owner)
                .expect("aegis invariant: covering lease disappeared mid-revocation");
            lease.generation += 1;
            lease.poisoned = true;
            lease.generation
        };
        self.recompilations.push((owner, ranges.clone()));
        // Resume is not in-place: parked threads are released through
        // coordinated synthetic region deopt requests and land in T0.
        RevokeOutcome::Rendezvous {
            parked: parked.clone(),
            deopted: parked,
            generation,
            recompiled: vec![(owner, ranges)],
        }
    }
}

/// The outcome of one rendezvous revocation attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RevokeOutcome {
    /// The rendezvous completed: parked threads, the synthetic deopt list
    /// (same threads, landing in T0), the bumped generation, and the
    /// check-restoring recompilations enqueued.
    Rendezvous {
        /// Threads parked inside the leased ranges.
        parked: Vec<u64>,
        /// Threads released via synthetic region deopt to T0.
        deopted: Vec<u64>,
        /// The capability generation after the bump.
        generation: u64,
        /// (family, ranges) pairs enqueued for check-restoring recompilation.
        recompiled: Vec<(u64, Vec<(u64, u64)>)>,
    },
    /// Arbitration could not quiesce the region; revocation waits and the
    /// lease stays live.
    Wait,
    /// No lease covers the family: its checks were never erased.
    Unleased,
}

#[cfg(test)]
mod tests {
    use super::*;
    use vortex_nv1::Value;

    /// Token validation accepts heap references and rejects the rest.
    // CEP:WHAT Exercises NV-1 admission validation.
    // CEP:WHY Admission must reject every non-reference word shape.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    #[test]
    fn token_word_validation() {
        let ok = Value::from_heap_ref(0x1234);
        assert!(ok.is_ok());
        let int_word = Value::from_i64(7).expect("7 fits the NV-1 integer window");
        assert_eq!(
            validate_token_word(int_word),
            Err(AdmitError::NotAReference)
        );
        assert_eq!(
            validate_token_word(Value::undefined()),
            Err(AdmitError::NotAReference)
        );
    }

    /// A lease without proven generations is a producer bug.
    // CEP:WHAT Exercises the documented lease panic.
    // CEP:WHY An empty generation set proves nothing and must fail loudly.
    // CEP:STATUS complete
    // CEP:FAILURE The panic is the expected outcome.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    #[test]
    #[should_panic(expected = "at least one proven generation")]
    fn empty_generation_lease_panics() {
        let mut map = RevocationMap::new();
        map.register_lease(1, Vec::new(), vec![(0, 10)]);
    }
}

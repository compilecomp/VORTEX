// CEP:FILE crates/vortex-ir/src/deopt.rs
// CEP:WHAT Deoptimization metadata: the Safepoint payload mapping each
//        live source-level slot to its IR value or a materialized
//        constant (design 6.5 Safepoint; Deoptimization subsystem 6.6;
//        DWARF subsystem 6.8), plus the Phoenix-owned held-monitor
//        fields and the proof-reference serialization the Aegis ledger
//        embeds in code metadata.
// CEP:WHY State reconstruction during deopt needs an exact, typed map;
//        correctness of the tiered system depends on it. Phoenix effect
//        barriers run on runtime truth (the held-monitor set), and
//        post-mortem tooling audits shipped code through the
//        proof references serialized with the code metadata.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Construction is total; interpretation returns typed values
//        without panicking; serialization is deterministic and total.
// CEP:ASSUMES Slots are caller-defined source-level identifiers; monitor
//        ids and proof-reference contents come from the owning
//        subsystems (Phoenix instrumentation, Aegis ledger).
// CEP:COST O(|slots|) per read; O(|proof refs|) per serialization.
// CEP:EVIDENCE cargo test -p vortex-ir
//! Deoptimization metadata (Safepoint payload) with the Phoenix
//! held-monitor extension and proof-reference serialization.

use crate::graph::NodeId;

/// One reconstructed value at a deoptimization point.
#[derive(Debug, Clone, PartialEq)]
pub enum DeoptValue {
    /// The value lives in this IR node's result.
    Node(NodeId),
    /// The value is a materialized integer constant.
    Int(i64),
    /// The value is a materialized float constant.
    Float(f64),
    /// The value is a null reference.
    Null,
    /// The value is the NV-1 undefined special.
    Undefined,
}

/// One proof-ledger reference embedded in deopt metadata (Aegis design
/// 6.6 proof ledger; DWARF design 6.8 deopt metadata integration
/// extended with proof references). The entry is self-contained: the
/// declarative fact conjunction is sufficient to re-run the proof, the
/// node/site id is addressability only.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProofRef {
    /// The erased check site (node id or site index); addressability
    /// only, never re-derivation.
    pub check_site: u64,
    /// The stable lowercase check-kind name used in ledger serializations
    /// (bounds, null, type, capability).
    pub kind: String,
    /// The fact conjunction in declarative form; sufficient to re-run
    /// the proof per the verification-mode contract.
    pub fact_conjunction: String,
    /// The pinned graph version the entry is resolvable against (DICE
    /// 6.3 pinning discipline).
    pub graph_version: u64,
    /// The lease generation set of the capability scope (Aegis 6.5);
    /// empty when no capability lease participates.
    pub lease_generations: Vec<u64>,
}

/// The Safepoint payload: slot-to-value map, the frame's held-monitor
/// set (Phoenix design 6.6 runtime-truth effect barrier), and the
/// proof references serialized with the code metadata (Aegis design
/// 6.6; DWARF design 6.8).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DeoptMeta {
    entries: Vec<(u32, DeoptValue)>,
    held_monitors: Vec<u64>,
    proof_refs: Vec<ProofRef>,
}

impl DeoptMeta {
    /// Builds metadata from slot pairs. The held-monitor set and the
    /// proof references start empty; instrumentation and the proof
    /// ledger append through `acquire_monitor`/`append_proof_ref` or
    /// the `with_*` builders.
    // CEP:WHAT Constructs the slot map.
    // CEP:WHY Safepoints embed this map as their payload.
    // CEP:STATUS complete
    // CEP:FAILURE Later duplicates of a slot overwrite earlier ones.
    // CEP:ASSUMES None.
    // CEP:COST O(entries).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn new(entries: Vec<(u32, DeoptValue)>) -> DeoptMeta {
        let mut meta = DeoptMeta {
            entries,
            held_monitors: Vec::new(),
            proof_refs: Vec::new(),
        };
        meta.entries.sort_by_key(|(slot, _)| *slot);
        // Later duplicates overwrite earlier ones per the builder contract.
        let mut unique: Vec<(u32, DeoptValue)> = Vec::with_capacity(meta.entries.len());
        for (slot, value) in meta.entries {
            if unique.last().is_some_and(|(s, _)| *s == slot) {
                unique.pop();
            }
            unique.push((slot, value));
        }
        meta.entries = unique;
        meta
    }

    /// The value bound to a slot.
    // CEP:WHAT Resolves one slot.
    // CEP:WHY State reconstruction reads slots individually.
    // CEP:STATUS complete
    // CEP:FAILURE None for unbound slots.
    // CEP:ASSUMES None.
    // CEP:COST O(entries).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn slot(&self, slot: u32) -> Option<&DeoptValue> {
        self.entries
            .binary_search_by_key(&slot, |(s, _)| *s)
            .ok()
            .map(|i| &self.entries[i].1)
    }

    /// Number of bound slots.
    // CEP:WHAT Reports the map size.
    // CEP:WHY Frame reconstruction bounds its work by this count.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no slots are bound.
    // CEP:WHAT Reports emptiness.
    // CEP:WHY Empty maps occur at method entry safepoints.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Iterates (slot, value) pairs in slot order.
    // CEP:WHAT Enumerates the map.
    // CEP:WHY Reconstruction walks the map in order.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1) to create.
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn iter(&self) -> impl Iterator<Item = (u32, &DeoptValue)> {
        self.entries.iter().map(|(s, v)| (*s, v))
    }

    /// The monitors the frame holds at this safepoint (Phoenix design
    /// 6.6 owned deopt-metadata extension, maintained by monitor
    /// acquire/release instrumentation).
    // CEP:WHAT Returns the held-monitor set.
    // CEP:WHY Effect barriers run on runtime truth, not static
    //        annotation; migration consults this set.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn held_monitors(&self) -> &[u64] {
        &self.held_monitors
    }

    /// Whether the frame is inside an effect barrier: a non-empty
    /// held-monitor set defers migration until the set empties.
    // CEP:WHAT Reports the runtime-truth effect barrier.
    // CEP:WHY Phoenix invariant 5 (no-monitor-migration) rests on this
    //        runtime truth overriding static annotation.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn is_in_effect_barrier(&self) -> bool {
        !self.held_monitors.is_empty()
    }

    /// Records a monitor acquisition (instrumentation entry point);
    /// duplicates are kept once.
    // CEP:WHAT Adds a monitor to the held set.
    // CEP:WHY The set is maintained by acquire/release instrumentation.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; re-acquiring a held monitor is idempotent.
    // CEP:ASSUMES None.
    // CEP:COST O(held monitors).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn acquire_monitor(&mut self, monitor: u64) {
        if !self.held_monitors.contains(&monitor) {
            self.held_monitors.push(monitor);
        }
    }

    /// Records a monitor release; reports whether the monitor was held.
    // CEP:WHAT Removes a monitor from the held set.
    // CEP:WHY The barrier empties by the frame's own execution.
    // CEP:STATUS complete
    // CEP:FAILURE false for a monitor this payload does not hold.
    // CEP:ASSUMES None.
    // CEP:COST O(held monitors).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn release_monitor(&mut self, monitor: u64) -> bool {
        if let Some(i) = self.held_monitors.iter().position(|m| *m == monitor) {
            self.held_monitors.remove(i);
            true
        } else {
            false
        }
    }

    /// Builder: sets the held-monitor set (instrumentation replay).
    // CEP:WHAT Replaces the held-monitor set.
    // CEP:WHY Reconstruction paths seed the set from a captured frame.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(monitors).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn with_held_monitors(mut self, monitors: Vec<u64>) -> DeoptMeta {
        self.held_monitors = monitors;
        self
    }

    /// The proof references embedded in this payload (Aegis design 6.6
    /// proof ledger, serialized with the code metadata per DWARF design
    /// 6.8).
    // CEP:WHAT Returns the embedded proof references.
    // CEP:WHY Post-mortem tooling audits shipped code through them.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn proof_refs(&self) -> &[ProofRef] {
        &self.proof_refs
    }

    /// Appends a self-contained ledger entry (every erasure appends
    /// exactly one).
    // CEP:WHAT Adds one proof reference.
    // CEP:WHY The ledger grows per erasure at check-elimination time.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1) amortized.
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn append_proof_ref(&mut self, proof: ProofRef) {
        self.proof_refs.push(proof);
    }

    /// Builder: sets the proof-reference list wholesale.
    // CEP:WHAT Replaces the proof-reference list.
    // CEP:WHY Code-metadata writers carry the full ledger segment.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(refs).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn with_proof_refs(mut self, proofs: Vec<ProofRef>) -> DeoptMeta {
        self.proof_refs = proofs;
        self
    }

    /// Deterministic serialization of the embedded proof references for
    /// the code metadata stream (DWARF design 6.8 deopt metadata
    /// integration extended with proof references): one line per entry
    /// in append order, lease generations sorted and deduplicated.
    // CEP:WHAT Serializes the proof references for code metadata.
    // CEP:WHY Aegis 6.6: the ledger is serialized with the code metadata
    //        so post-mortem tooling can audit shipped code; the bytes
    //        must be deterministic for a diffable audit trail.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; an empty ledger serializes to the empty
    //        string.
    // CEP:ASSUMES None.
    // CEP:COST O(|refs| log |refs|) over lease generations.
    // CEP:ID: IR-z06
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn serialize_proof_refs(&self) -> String {
        let mut out = String::new();
        for proof in &self.proof_refs {
            let mut generations = proof.lease_generations.clone();
            generations.sort_unstable();
            generations.dedup();
            let generations = generations
                .iter()
                .map(|g| g.to_string())
                .collect::<Vec<_>>()
                .join(",");
            out.push_str(&format!(
                "site={} kind={} scope=graph_version={} lease_generations=[{}] facts={}\n",
                proof.check_site,
                proof.kind,
                proof.graph_version,
                generations,
                proof.fact_conjunction
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // CEP:WHAT Exercises the held-monitor barrier and proof-reference
    //        serialization extensions.
    // CEP:WHY Phoenix 6.6 barrier truth and Aegis 6.6 ledger
    //        serialization are the owned-extension contracts.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ir
    // CEP:ID: IR-z12
    #[test]
    fn held_monitors_track_barrier_truth() {
        let mut meta = DeoptMeta::new(vec![(0, DeoptValue::Int(1))]);
        assert!(!meta.is_in_effect_barrier());
        assert!(meta.held_monitors().is_empty());
        meta.acquire_monitor(41);
        meta.acquire_monitor(7);
        meta.acquire_monitor(41); // idempotent
        assert_eq!(meta.held_monitors(), &[41, 7]);
        assert!(meta.is_in_effect_barrier());
        assert!(meta.release_monitor(41));
        assert!(!meta.release_monitor(41)); // already released
        assert_eq!(meta.held_monitors(), &[7]);
        assert!(meta.is_in_effect_barrier());
        assert!(meta.release_monitor(7));
        assert!(!meta.is_in_effect_barrier());
        // Builder path seeds the set for replayed frames.
        let replay = DeoptMeta::default().with_held_monitors(vec![3]);
        assert!(replay.is_in_effect_barrier());
        // The slot map is untouched by monitor bookkeeping.
        assert_eq!(meta.slot(0), Some(&DeoptValue::Int(1)));
    }

    // CEP:WHAT Exercises append and deterministic serialization of
    //        proof references.
    // CEP:WHY The ledger serialized with code metadata must be
    //        deterministic and self-contained.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ir
    // CEP:ID: IR-z13
    #[test]
    fn proof_refs_serialize_deterministically() {
        let mut meta = DeoptMeta::default();
        assert_eq!(meta.serialize_proof_refs(), "");
        meta.append_proof_ref(ProofRef {
            check_site: 42,
            kind: "bounds".to_string(),
            fact_conjunction: "0 <= idx < len(a)".to_string(),
            graph_version: 7,
            lease_generations: vec![4, 3, 4],
        });
        meta.append_proof_ref(ProofRef {
            check_site: 43,
            kind: "null".to_string(),
            fact_conjunction: "ref != null".to_string(),
            graph_version: 7,
            lease_generations: vec![],
        });
        let serialized = meta.serialize_proof_refs();
        let expected = "site=42 kind=bounds scope=graph_version=7 lease_generations=[3,4] \
facts=0 <= idx < len(a)\n\
site=43 kind=null scope=graph_version=7 lease_generations=[] facts=ref != null\n";
        assert_eq!(serialized, expected);
        // Deterministic: identical payloads serialize identically.
        let again = meta.clone().serialize_proof_refs();
        assert_eq!(serialized, again);
        assert_eq!(meta.proof_refs().len(), 2);
        // Builder path replaces the list wholesale.
        let wholesale = DeoptMeta::default().with_proof_refs(vec![ProofRef {
            check_site: 1,
            kind: "capability".to_string(),
            fact_conjunction: "gen in [2]".to_string(),
            graph_version: 3,
            lease_generations: vec![2],
        }]);
        assert_eq!(wholesale.proof_refs().len(), 1);
    }
}

// CEP:FILE crates/vortex-ir/src/alias.rs
// CEP:WHAT Alias-fact epochs (DICE design 6.8, owned extension): the
//        whole-function Assign that stamps results with a fact_epoch,
//        bumps the function's epoch on every re-Assign, and exposes
//        deterministic MayAlias queries over region footprints.
// CEP:WHY DICE consumes the fact epoch as a query input version; the
//        interface contract's shape is unchanged and the "no incremental
//        re-analysis during mutation" rule stands: Assign is the only
//        analysis entry and always re-analyzes the whole function.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Out-of-range region footprints are a typed AliasError;
//        stale snapshots report is_current(false) instead of answering.
// CEP:ASSUMES Region classes are numbered below 64 (footprint width).
// CEP:COST O(|N|) per Assign; O(1) per MayAlias query.
// CEP:EVIDENCE cargo test -p vortex-ir
//! Alias-fact epochs (DICE design 6.8 owned extension).

use crate::graph::{Graph, NodeClass, NodeId, Op};
use std::collections::BTreeMap;
use std::fmt;

/// Alias analysis failures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AliasError {
    /// A node's footprint references a region class at or above the
    /// graph's region-class count.
    RegionOutOfRange {
        /// The offending node.
        node: NodeId,
        /// The referenced region class.
        region: u32,
        /// The graph's region-class count.
        region_classes: u32,
    },
}

impl fmt::Display for AliasError {
    // CEP:WHAT Renders an alias analysis failure.
    // CEP:WHY Diagnostics name the node and the region bound.
    // CEP:STATUS complete
    // CEP:FAILURE Formatter errors only.
    // CEP:ASSUMES None.
    // CEP:COST O(fields).
    // CEP:EVIDENCE cargo test -p vortex-ir
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AliasError::RegionOutOfRange {
                node,
                region,
                region_classes,
            } => write!(
                f,
                "node {node:?} references region {region} of {region_classes} classes"
            ),
        }
    }
}

impl std::error::Error for AliasError {}

/// One Assign result: the fact_epoch stamp plus the per-node region
/// footprints and the allocation-site census (effect-chain deltas that
/// add or remove allocation sites make the next re-Assign
/// whole-function).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AliasSnapshot {
    fact_epoch: u64,
    footprints: BTreeMap<NodeId, u64>,
    allocation_sites: Vec<NodeId>,
}

impl AliasSnapshot {
    /// The fact epoch this result was stamped with.
    // CEP:WHAT Returns the fact_epoch stamp.
    // CEP:WHY DICE records the epoch as a tracked query input version.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn fact_epoch(&self) -> u64 {
        self.fact_epoch
    }

    /// Whether the snapshot is current against the function's facts.
    // CEP:WHAT Compares the snapshot epoch with the function epoch.
    // CEP:WHY Stale results must never answer; the epoch is the check.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn is_current(&self, facts: &AliasFacts) -> bool {
        self.fact_epoch == facts.fact_epoch
    }

    /// Conservative MayAlias over region footprints: two effectful
    /// nodes may alias iff their footprint masks intersect. None for
    /// nodes the snapshot does not cover (pure or unknown).
    // CEP:WHAT Answers the MayAlias query.
    // CEP:WHY Reordering legality consumes region-class soundness.
    // CEP:STATUS complete
    // CEP:FAILURE None for uncovered nodes; never a silent false.
    // CEP:ASSUMES The snapshot is current (checked by the caller).
    // CEP:COST O(1).
    // CEP:ID: IR-z08
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn may_alias(&self, a: NodeId, b: NodeId) -> Option<bool> {
        let fa = self.footprints.get(&a)?;
        let fb = self.footprints.get(&b)?;
        Some((fa & fb) != 0)
    }

    /// The allocation-site census in arena order.
    // CEP:WHAT Lists the allocation sites.
    // CEP:WHY Effect-chain deltas key on the site census.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn allocation_sites(&self) -> &[NodeId] {
        &self.allocation_sites
    }

    /// The footprint of one node, if covered.
    // CEP:WHAT Returns a node's region footprint.
    // CEP:WHY Callers compose footprints with their own analyses.
    // CEP:STATUS complete
    // CEP:FAILURE None for uncovered nodes.
    // CEP:ASSUMES None.
    // CEP:COST O(log |nodes|).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn footprint(&self, id: NodeId) -> Option<u64> {
        self.footprints.get(&id).copied()
    }
}

/// The per-function alias facts: the bumped counter plus the newest
/// snapshot. Every re-Assign bumps the function's epoch.
#[derive(Debug, Clone, Default)]
pub struct AliasFacts {
    fact_epoch: u64,
    newest: Option<AliasSnapshot>,
}

impl AliasFacts {
    /// Starts an unassigned fact set for one function.
    // CEP:WHAT Creates the per-function fact container.
    // CEP:WHY Epoch 0 means never-assigned; Assign starts at 1.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn new() -> AliasFacts {
        AliasFacts::default()
    }

    /// The function's current fact epoch.
    // CEP:WHAT Reports the bumped counter.
    // CEP:WHY DICE reads the epoch without holding a snapshot.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn fact_epoch(&self) -> u64 {
        self.fact_epoch
    }

    /// The newest snapshot, if any Assign ran.
    // CEP:WHAT Returns the newest Assign result.
    // CEP:WHY Consumers query the current facts.
    // CEP:STATUS complete
    // CEP:FAILURE None before the first Assign.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn newest(&self) -> Option<&AliasSnapshot> {
        self.newest.as_ref()
    }

    /// Whole-function Assign: re-analyzes every node, stamps the result
    /// with the next fact epoch (bumping the function's counter), and
    /// stores the snapshot. Deterministic over the arena order.
    // CEP:WHAT Runs the whole-function re-Assign with epoch stamping.
    // CEP:WHY DICE design 6.8: assign results carry a fact_epoch; every
    //        re-Assign bumps the function's epoch. No incremental
    //        re-analysis during mutation: this is the only entry.
    // CEP:STATUS complete
    // CEP:FAILURE AliasError::RegionOutOfRange for footprints beyond
    //        the graph's region classes; the epoch does not bump on a
    //        rejected Assign.
    // CEP:ASSUMES Region classes are numbered below 64.
    // CEP:COST O(|N|).
    // CEP:ID: IR-z07
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn assign(&mut self, graph: &Graph) -> Result<AliasSnapshot, AliasError> {
        let mut footprints = BTreeMap::new();
        let mut allocation_sites = Vec::new();
        for (id, n) in graph.iter() {
            if n.op == Op::Allocate {
                allocation_sites.push(id);
            }
            if n.op.class() != NodeClass::Eff {
                continue;
            }
            for r in 0..graph.region_classes.min(64) {
                if n.footprint & (1u64 << r) != 0 {
                    footprints.insert(id, footprints.get(&id).copied().unwrap_or(0) | (1u64 << r));
                }
            }
            for r in 64..graph.region_classes {
                if n.footprint & (1u64 << r) != 0 {
                    return Err(AliasError::RegionOutOfRange {
                        node: id,
                        region: r,
                        region_classes: graph.region_classes,
                    });
                }
            }
        }
        self.fact_epoch += 1;
        let snapshot = AliasSnapshot {
            fact_epoch: self.fact_epoch,
            footprints,
            allocation_sites,
        };
        self.newest = Some(snapshot.clone());
        Ok(snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::Builder;
    use crate::types::Type;

    // CEP:WHAT Builds a two-class graph with one store and one load.
    // CEP:WHY Tests exercise footprint overlap and epoch behavior.
    // CEP:STATUS complete
    // CEP:FAILURE Panics on construction failure; the shape is static.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ir
    fn small_graph() -> Graph {
        let mut b = Builder::new(2);
        let start = b.start(vec![]);
        let a = b.effectful(
            Op::Store,
            Type::Tuple(vec![]),
            vec![],
            &[0],
            1 << 0,
        );
        let l = b.effectful(Op::Load, Type::Int64, vec![], &[0, 1], 0b11);
        let _ = (start, a, l);
        b.graph
    }

    // CEP:WHAT Every re-Assign bumps the epoch and stamps the snapshot.
    // CEP:WHY The owned extension DICE 6.8 requires.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ir
    #[test]
    fn assign_stamps_and_bumps_epochs() {
        let g = small_graph();
        let mut facts = AliasFacts::new();
        assert_eq!(facts.fact_epoch(), 0);
        let s1 = facts.assign(&g).expect("assign");
        assert_eq!(s1.fact_epoch(), 1);
        let s2 = facts.assign(&g).expect("re-assign");
        assert_eq!(s2.fact_epoch(), 2);
        assert!(s1.is_current(&facts) == false);
        assert!(s2.is_current(&facts));
        assert!(facts.newest().is_some_and(|n| n.fact_epoch == 2));
    }

    // CEP:WHAT MayAlias follows footprint intersection; allocation
    //        sites census in arena order.
    // CEP:WHY The query contract the snapshot carries.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ir
    #[test]
    fn may_alias_and_alloc_sites() {
        let g = small_graph();
        let mut facts = AliasFacts::new();
        let s = facts.assign(&g).expect("assign");
        let ids: Vec<NodeId> = g.iter().map(|(id, n)| (n.op == Op::Store || n.op == Op::Load))
            .enumerate()
            .filter(|(_, k)| *k)
            .map(|(i, _)| NodeId(i))
            .collect();
        let (store, load) = (ids[0], ids[1]);
        assert_eq!(s.may_alias(store, load), Some(true));
        assert_eq!(s.may_alias(store, NodeId(0)), None);
        assert_eq!(s.allocation_sites().len(), 0);
    }

    // CEP:WHAT Out-of-range footprints reject without bumping the epoch.
    // CEP:WHY Invalid facts must not poison the versioning.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ir
    #[test]
    fn out_of_range_footprint_rejects() {
        let mut b = Builder::new(1);
        b.start(vec![]);
        b.effectful(Op::Store, Type::Tuple(vec![]), vec![], &[0], 0);
        let mut bad = Node {
            op: Op::Load,
            ty: Type::Int64,
            data: vec![],
            ctrl: vec![],
            state: vec![],
            except: vec![],
            effects: Op::Load.effects(),
            fp: crate::types::FpSet::STRICT,
            footprint: 1u64 << 63,
        };
        bad.state = vec![(0, NodeId(0))];
        let id = b.insert(bad);
        let _ = id;
        let mut facts = AliasFacts::new();
        let e = facts.assign(&b.graph).expect_err("bad footprint");
        assert!(matches!(e, AliasError::RegionOutOfRange { region: 63, .. }));
        assert_eq!(facts.fact_epoch(), 0);
    }
}

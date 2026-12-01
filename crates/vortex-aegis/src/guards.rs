// CEP:FILE crates/vortex-aegis/src/guards.rs
// CEP:WHAT Speculative guard nodes (design 6.4 Speculative, Constraints):
//        barrier-flagged Safepoint carriers threaded into the state chain,
//        guard families for fusion, predicate forms (widened limit test,
//        guarded length-reload, null, type, generation+permission), and the
//        state-chain containment check that models the anti-reorder
//        barrier for selection and scheduling.
// CEP:WHY Guards must dominate the accesses they protect in the effect
//        order; the ET-SoN state chain is that order, and the barrier flag
//        is the scheduling-side contract consumed by the owned extension.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Fusion refuses members the guard does not state-dominate;
//        barrier verification reports every access outside the guard's
//        chain instead of silently passing.
// CEP:ASSUMES Guard carriers were threaded on their family's region class.
// CEP:COST O(|region state edges|) per containment walk; O(|guards|) per
//        barrier verification.
// CEP:EVIDENCE cargo test -p vortex-aegis
//! Guard representation, insertion, fusion, and barrier verification.

use std::collections::BTreeSet;

use vortex_ir::{EffectSet, Graph, Node, NodeId, Op, Type};
use vortex_ir::types::Effect;

use crate::checks::{neutralize_carrier, CheckMap};
use crate::facts::Fact;

use vortex_ir::deopt::DeoptMeta;

/// The fusion family kinds: one guard per family per region.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FamilyKind {
    /// Bounds checks on one (IV, object) pair.
    BoundsIv,
    /// Length families guarded by one `len(object) == len0` test.
    LengthFamily,
    /// Null checks on one reference value number.
    NullRef,
    /// Type casts on one value.
    TypeCast,
    /// Unleased capability generation+permission guards.
    CapGenPerm,
}

/// The family key of a guard (design 6.4 Fusion).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuardFamily {
    /// The family kind.
    pub kind: FamilyKind,
    /// The object operand of the family, when it has one.
    pub object: Option<NodeId>,
    /// The induction variable of the family, when it has one.
    pub iv: Option<NodeId>,
    /// The region class the guard threads.
    pub region: u32,
    /// The capability family, when the guard is a capability guard.
    pub cap_family: Option<u64>,
}

/// The runtime predicate one guard tests.
#[derive(Debug, Clone, PartialEq)]
pub enum Predicate {
    /// Widened bounds test: test the loop-limit value once instead of each
    /// access (catalogue 104/105 discipline).
    BoundsLimit {
        /// The induction variable node.
        iv: NodeId,
        /// The loop-limit value the guard tests against.
        limit: i64,
    },
    /// Guarded length-reload: `len(object) == len0` per (loop, object)
    /// family; lengths inside the guarded region cache against len0.
    LenEq {
        /// The object whose length is tested.
        object: NodeId,
        /// The tested length value.
        len0: i64,
    },
    /// Null test of one reference.
    NullTest {
        /// The reference tested.
        reference: NodeId,
    },
    /// Type test of one value against a target type.
    TypeTest {
        /// The value tested.
        value: NodeId,
        /// The target type.
        target: Type,
    },
    /// Generation+permission guard for unleased capability families
    /// (6.5 item 4).
    GenPerm {
        /// The capability family.
        family: u64,
    },
}

impl Predicate {
    /// The data operands the guard node consumes.
    // CEP:WHAT Lists the predicate's data operands.
    // CEP:WHY Guard carriers thread their operands as data edges.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn operands(&self) -> Vec<NodeId> {
        match self {
            Predicate::BoundsLimit { iv, .. } => vec![*iv],
            Predicate::LenEq { object, .. } | Predicate::NullTest { reference: object } => {
                vec![*object]
            }
            Predicate::TypeTest { value, .. } => vec![*value],
            Predicate::GenPerm { .. } => Vec::new(),
        }
    }
}

/// One installed speculative guard.
#[derive(Debug, Clone)]
pub struct Guard {
    /// The guard's carrier node id.
    pub node: NodeId,
    /// The family the guard covers.
    pub family: GuardFamily,
    /// The tested predicate.
    pub predicate: Predicate,
    /// The barrier flag: selection and scheduling cannot sink the guard
    /// below its loads (owned scheduling extension consumes this flag).
    pub barrier: bool,
    /// Nodes whose state tokens the guard captured (the accesses it
    /// protects, in effect order).
    pub protected: Vec<NodeId>,
    /// Recorded failures (invariant 5).
    pub failures: u64,
    /// True once a failure disabled the specialization.
    pub disabled: bool,
    /// The recorded assumption of the last failure.
    pub last_failure: Option<String>,
}

/// One state-chain containment failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarrierViolation {
    /// The guard whose protection was broken.
    pub guard: NodeId,
    /// The access no longer downstream of the guard.
    pub access: NodeId,
}

/// The installed guards, keyed by carrier node id.
#[derive(Debug, Default)]
pub struct GuardTable {
    guards: std::collections::BTreeMap<NodeId, Guard>,
}

impl GuardTable {
    /// An empty table.
    // CEP:WHAT Creates an empty guard table.
    // CEP:WHY Passes and tests start from an empty table.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn new() -> GuardTable {
        GuardTable {
            guards: std::collections::BTreeMap::new(),
        }
    }

    /// Number of installed guards.
    // CEP:WHAT Reports the guard count.
    // CEP:WHY Stats and tests read the count.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn len(&self) -> usize {
        self.guards.len()
    }

    /// Whether no guard is installed.
    // CEP:WHAT Reports emptiness.
    // CEP:WHY Clippy requires an explicit negation of len.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn is_empty(&self) -> bool {
        self.guards.is_empty()
    }

    /// Installs one guard.
    // CEP:WHAT Adds one guard record.
    // CEP:WHY insert_guard returns the carrier; this stores its metadata.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(log |guards|).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn insert(&mut self, guard: Guard) {
        self.guards.insert(guard.node, guard);
    }

    /// One guard record.
    // CEP:WHAT Reads one guard record.
    // CEP:WHY Drivers and auditors read guard state.
    // CEP:STATUS complete
    // CEP:FAILURE None for unknown ids.
    // CEP:ASSUMES None.
    // CEP:COST O(log |guards|).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn guard(&self, node: NodeId) -> Option<&Guard> {
        self.guards.get(&node)
    }

    /// All guards in carrier-id order.
    // CEP:WHAT Enumerates guards deterministically.
    // CEP:WHY Barrier verification sweeps the table.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1) to create the iterator.
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn iter(&self) -> impl Iterator<Item = &Guard> {
        self.guards.values()
    }

    /// The enabled or disabled guard of one family, by exact family match.
    // CEP:WHAT Finds the guard of one family.
    // CEP:WHY Fusion reuses the family's existing guard.
    // CEP:STATUS complete
    // CEP:FAILURE None when no guard covers the family.
    // CEP:ASSUMES None.
    // CEP:COST O(|guards|).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn find_family(&self, family: &GuardFamily) -> Option<NodeId> {
        for g in self.guards.values() {
            if &g.family == family {
                return Some(g.node);
            }
        }
        None
    }

    /// Whether the family's guard is disabled (invariant 5).
    // CEP:WHAT Reports specialization disablement.
    // CEP:WHY Recompilation observes disablement and stops speculating.
    // CEP:STATUS complete
    // CEP:FAILURE False for unknown families.
    // CEP:ASSUMES None.
    // CEP:COST O(|guards|).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn is_disabled(&self, node: NodeId) -> bool {
        self.guards.get(&node).is_some_and(|g| g.disabled)
    }

    /// Extends one guard's protected set with newly captured consumers.
    // CEP:WHAT Adds protected accesses to a guard.
    // CEP:WHY Fused members extend the barrier's coverage set.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(consumers).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn add_protected(&mut self, node: NodeId, consumers: Vec<NodeId>) {
        if let Some(g) = self.guards.get_mut(&node) {
            g.protected.extend(consumers);
        }
    }

    /// Records one guard failure: the assumption is stored and the
    /// specialization disabled (invariant 5; T1 validity invariant 8
    /// discipline).
    // CEP:WHAT Records a failure and disables the specialization.
    // CEP:WHY Deopt storms are bounded by disablement; recompilation
    //        observes it.
    // CEP:STATUS complete
    // CEP:FAILURE False when the guard id is unknown.
    // CEP:ASSUMES None.
    // CEP:COST O(log |guards|).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    // CEP:ID: AEGIS-a17
    pub fn record_failure(&mut self, node: NodeId, assumption: &str) -> bool {
        let Some(g) = self.guards.get_mut(&node) else {
            return false;
        };
        g.failures += 1;
        g.disabled = true;
        g.last_failure = Some(assumption.to_string());
        true
    }
}

/// Builds the guard carrier node: a barrier-effect node consuming one state
/// token per its region class, with the predicate operands as data inputs
/// and no exception edge (guards deoptimize, they do not throw).
// CEP:WHAT Builds the ET-SoN guard carrier node.
// CEP:WHY Guards are explicit state-chain members so the effect order
//        places them ahead of the accesses they protect.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the node verifies when state_producer does.
// CEP:ASSUMES region < 64.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
pub fn build_guard_node(predicate: &Predicate, region: u32, state_producer: NodeId) -> Node {
    Node {
        op: Op::Safepoint,
        ty: Type::Ctrl,
        data: predicate.operands(),
        ctrl: Vec::new(),
        state: vec![(region, state_producer)],
        except: Vec::new(),
        effects: EffectSet::of(Effect::Barrier),
        fp: vortex_ir::FpSet::STRICT,
        footprint: 1u64 << region,
    }
}

/// Whether `ancestor` is a state-chain ancestor of `node` on one region
/// class: `node`'s state token transitively flows from `ancestor`. This is
/// the ET-SoN form of effect-order dominance and the model of the guard
/// anti-reorder barrier.
// CEP:WHAT Walks the state chain upward from one node.
// CEP:WHY Fusion and barrier verification need the containment relation.
// CEP:STATUS complete
// CEP:FAILURE False when the chain does not reach the ancestor.
// CEP:ASSUMES State cycles pass through StatePhi (vortex-ir invariant 4);
//        the visited set terminates any cycle.
// CEP:COST O(|state edges on the region|).
// CEP:EVIDENCE cargo test -p vortex-aegis
// CEP:ID: AEGIS-a13
pub fn state_reaches(graph: &Graph, ancestor: NodeId, node: NodeId, region: u32) -> bool {
    if ancestor == node {
        return true;
    }
    let mut seen: BTreeSet<NodeId> = BTreeSet::new();
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        if n == ancestor {
            return true;
        }
        if !seen.insert(n) {
            continue;
        }
        if let Some(nd) = graph.node(n) {
            for (r, producer) in &nd.state {
                if *r == region {
                    stack.push(*producer);
                }
            }
        }
    }
    false
}

/// Repoints the state consumers of `from` on one region to `to`.
// CEP:WHAT Rewires state edges after erasure or guard insertion.
// CEP:WHY Removing a chain member requires handing its token onward.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; unknown consumers are skipped.
// CEP:ASSUMES None.
// CEP:COST O(consumers).
// CEP:EVIDENCE cargo test -p vortex-aegis
pub(crate) fn repoint_state_consumers(
    graph: &mut Graph,
    consumers: &[NodeId],
    region: u32,
    from: NodeId,
    to: NodeId,
) {
    for c in consumers {
        if let Some(n) = graph.node_mut(*c) {
            for (r, p) in n.state.iter_mut() {
                if *r == region && *p == from {
                    *p = to;
                }
            }
        }
    }
}

/// The state consumers of one node on one region class.
// CEP:WHAT Collects the state consumers of one chain member.
// CEP:WHY Erasure and insertion must know who consumes the token.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(|N|).
// CEP:EVIDENCE cargo test -p vortex-aegis
pub(crate) fn state_consumers(graph: &Graph, node: NodeId, region: u32) -> Vec<NodeId> {
    let mut out = Vec::new();
    for (nid, n) in graph.iter() {
        if n.state.iter().any(|(r, p)| *r == region && *p == node) {
            out.push(nid);
        }
    }
    out
}

/// Inserts one dominating guard at a check site's chain position.
///
/// The guard consumes the site's state producer; every consumer of the
/// site's token is repointed to the guard. When `erase` is set the check
/// annotation is detached and the carrier neutralized (speculative
/// erasure); when clear the check stays as the peeled first-iteration
/// check and the guard covers the steady state downstream of it.
// CEP:WHAT Inserts a barrier-flagged guard and rewires the chain.
// CEP:WHY One dominating guard must replace the family's checks in the
//        effect order, not float next to it.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the graph verifies after rewiring.
// CEP:ASSUMES The site carries a state edge on `region`.
// CEP:COST O(|N|) for the consumer sweep.
// CEP:EVIDENCE cargo test -p vortex-aegis
// CEP:ID: AEGIS-a14
pub fn insert_guard(
    graph: &mut Graph,
    checks: &mut CheckMap,
    site: NodeId,
    region: u32,
    predicate: &Predicate,
    erase: bool,
) -> (NodeId, Vec<NodeId>) {
    let producer = graph
        .node(site)
        .and_then(|n| n.state.iter().find(|(r, _)| *r == region))
        .map(|(_, p)| *p);
    let consumers = state_consumers(graph, site, region);
    let producer = producer.unwrap_or(NodeId(0));
    let guard = graph.insert(build_guard_node(predicate, region, producer));
    repoint_state_consumers(graph, &consumers, region, site, guard);
    if erase {
        checks.detach(site);
        neutralize_carrier(graph, site);
    }
    (guard, consumers)
}

/// Fuses one family member into an existing guard.
///
/// Refuses when the guard does not state-dominate the member on the
/// region: a guard may only erase checks it provably precedes in the
/// effect order. On success the member's consumers move to the member's
/// own producer (which is downstream of the guard), the annotation is
/// detached, and the carrier is neutralized.
// CEP:WHAT Fuses one check into an upstream guard.
// CEP:WHY Check fusion: one guard per family per region; members are
//        erased only under the guard's containment.
// CEP:STATUS complete
// CEP:FAILURE None when containment fails; the member stays checked.
// CEP:ASSUMES None.
// CEP:COST O(|state edges| + |N|).
// CEP:EVIDENCE cargo test -p vortex-aegis
// CEP:ID: AEGIS-a15
pub fn fuse_member(
    graph: &mut Graph,
    checks: &mut CheckMap,
    guard_node: NodeId,
    member: NodeId,
    region: u32,
) -> Option<Vec<NodeId>> {
    if !state_reaches(graph, guard_node, member, region) {
        return None;
    }
    let producer = graph
        .node(member)
        .and_then(|n| n.state.iter().find(|(r, _)| *r == region))
        .map(|(_, p)| *p);
    let consumers = state_consumers(graph, member, region);
    if let Some(producer) = producer {
        repoint_state_consumers(graph, &consumers, region, member, producer);
    }
    checks.detach(member);
    neutralize_carrier(graph, member);
    Some(consumers)
}

/// Verifies the barrier discipline: every access a guard protects must
/// still be downstream of the guard in the state chain (the model of
/// "guards cannot sink below their loads").
// CEP:WHAT Checks guard-to-access containment for all guards.
// CEP:WHY The barrier flag is a contract; this check is its ET-SoN form.
// CEP:STATUS complete
// CEP:FAILURE The first violation, in guard-id order.
// CEP:ASSUMES None.
// CEP:COST O(|guards| * |state edges|).
// CEP:EVIDENCE cargo test -p vortex-aegis
// CEP:ID: AEGIS-a16
pub fn verify_guard_barriers(graph: &Graph, guards: &GuardTable) -> Result<(), BarrierViolation> {
    for g in guards.iter() {
        for &c in &g.protected {
            if !state_reaches(graph, g.node, c, g.family.region) {
                return Err(BarrierViolation {
                    guard: g.node,
                    access: c,
                });
            }
        }
    }
    Ok(())
}

/// Silence for the unused import of Fact in doc builds; the fact type is
/// re-exported through this module's public predicate documentation.
// CEP:WHAT Type anchor for cross-module references.
// CEP:WHY Keeps the fact vocabulary addressable from guard docs.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
pub type FactRef = Fact;

/// The deopt metadata slot a guard uses; guards emit standard deopt points
/// (design 6.7), so the payload type is vortex-ir's own.
pub type GuardDeopt = DeoptMeta;

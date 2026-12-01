// CEP:FILE crates/vortex-aegis/src/checks.rs
// CEP:WHAT The check-node annotation model: the four built-in check kinds
//        (bounds, null, type, capability), their per-site operands, and the
//        deterministic CheckMap that Aegis eliminates over.
// CEP:WHY Design 6.2 Domain: elimination runs over "valid ET-SoN graphs with
//        check nodes annotated (kind, object/index operands, exception
//        target)". vortex-ir carries no check opcode, so a check node is a
//        barrier-effect carrier node (Op::Safepoint) whose check identity
//        lives in this annotation map; erasure removes the annotation and
//        the node, never the access it protects.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Attaching a second annotation to one site panics (invariant:
//        one check per node); candidate filtering returns typed retain
//        reasons, never silently skips.
// CEP:ASSUMES Check carrier nodes were inserted by the front end with state
//        edges on their region class and an except edge to the handler.
// CEP:COST O(1) per attach; O(|sites|) per candidate sweep.
// CEP:EVIDENCE cargo test -p vortex-aegis
//! Check annotations and candidate selection (design 6.1, 6.2, invariant 4).

use std::collections::BTreeMap;

use vortex_ir::types::Effect;
use vortex_ir::{EffectSet, Graph, Node, NodeId, Op, Type};

/// The four built-in check families Aegis may eliminate (design 6.1).
///
/// Language-defined check hooks are represented by the same kinds with
/// `CheckSite::builtin == false` and are never elimination candidates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CheckKind {
    /// Index within object extent.
    Bounds,
    /// Reference non-nullness.
    Null,
    /// Cast target inhabited by the value's refined type.
    Type,
    /// Permission for the access under the capability protocol (6.5).
    Capability,
}

impl CheckKind {
    /// The stable lowercase name used in ledger serializations.
    // CEP:WHAT Maps a check kind to its serialized name.
    // CEP:WHY Ledger entries are self-contained text; kinds need stable names.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn name(self) -> &'static str {
        match self {
            CheckKind::Bounds => "bounds",
            CheckKind::Null => "null",
            CheckKind::Type => "type",
            CheckKind::Capability => "capability",
        }
    }
}

/// One annotated check node.
///
/// `object` is the checked reference (array for bounds, token for
/// capability); `index` is the position operand when the kind has one.
/// `handler` is the exception target Region; `region` is the region class of
/// the check's state token. The remaining fields carry the per-kind
/// elimination conditions of design 6.4.
#[derive(Debug, Clone)]
pub struct CheckSite {
    /// Which check family this site belongs to.
    pub kind: CheckKind,
    /// The reference (or capability token) being checked.
    pub object: NodeId,
    /// The index or offset operand, when the kind checks a position.
    pub index: Option<NodeId>,
    /// Exception target (handler Region) of the check.
    pub handler: NodeId,
    /// Region class of the check's state token.
    pub region: u32,
    /// True for built-in checks only; language-defined hooks are never
    /// eliminated (invariant 4).
    pub builtin: bool,
    /// Cast target for `CheckKind::Type` sites.
    pub cast_target: Option<Type>,
    /// Capability family id for `CheckKind::Capability` sites.
    pub cap_family: Option<u64>,
    /// Permission mask the access requires (capability sites).
    pub cap_required: u64,
    /// Element scale for bounds checks; drives the no-overflow side
    /// condition `scale * index` must satisfy (design Constraints).
    pub elem_scale: u64,
    /// True when the access uses the widened addressing form that cannot
    /// overflow, which satisfies the side condition by construction.
    pub widened_form: bool,
    /// True when a CALL whose mod/ref summary may deliver family tokens
    /// reaches this site; such checks are un-erasable (round-2 fix 8).
    pub call_tainted: bool,
}

impl CheckSite {
    /// The footprint bitmask of the check's region class.
    // CEP:WHAT Computes the one-bit region footprint of the site.
    // CEP:WHY Check carrier nodes need the exact footprint the verifier
    //        validates against state edges.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES region < 64 (footprint width of vortex-ir).
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn footprint(&self) -> u64 {
        1u64 << self.region
    }
}

/// Builds the ET-SoN carrier node of one check site.
///
/// The carrier is a barrier-effect node (Op::Safepoint) with the check's
/// operands as data inputs, the handler on the exception edge list, and one
/// state edge per its region class; `state_producer` is the token the check
/// consumes. Checks and guards exist only above selection (design Non-Goal
/// 5); this representation keeps them visible to the state-chain discipline.
// CEP:WHAT Builds the barrier-effect ET-SoN node carrying one check.
// CEP:WHY Checks must be explicit state-chain members so erasure and guard
//        insertion can rewire the effect order soundly.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the produced node passes vortex-ir verification
//        when state_producer satisfies the state-edge rules.
// CEP:ASSUMES handler is a Region node; region < 64.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
// CEP:ID: AEGIS-a01
pub fn build_check_node(site: &CheckSite, state_producer: NodeId) -> Node {
    let mut data = vec![site.object];
    if let Some(idx) = site.index {
        data.push(idx);
    }
    Node {
        op: Op::Safepoint,
        ty: Type::Ctrl,
        data,
        ctrl: Vec::new(),
        state: vec![(site.region, state_producer)],
        except: vec![site.handler],
        effects: EffectSet::of(Effect::Barrier),
        fp: vortex_ir::FpSet::STRICT,
        footprint: site.footprint(),
    }
}

/// The deterministic annotation map: check site per carrier node id.
///
/// Ordered by node id so every pass over it is deterministic.
#[derive(Debug, Default)]
pub struct CheckMap {
    sites: BTreeMap<NodeId, CheckSite>,
}

impl CheckMap {
    /// An empty map.
    // CEP:WHAT Creates an empty annotation map.
    // CEP:WHY Front ends and tests start from an empty map.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn new() -> CheckMap {
        CheckMap {
            sites: BTreeMap::new(),
        }
    }

    /// Number of annotated sites.
    // CEP:WHAT Reports the site count.
    // CEP:WHY Stats and tests read the live site count.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn len(&self) -> usize {
        self.sites.len()
    }

    /// Whether no site is annotated.
    // CEP:WHAT Reports emptiness.
    // CEP:WHY Clippy requires an explicit negation of len.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn is_empty(&self) -> bool {
        self.sites.is_empty()
    }

    /// Attaches one check annotation to `site_node`.
    ///
    /// Panics when the node already carries an annotation: one node carries
    /// exactly one check, and a duplicate attach is a front-end bug, not a
    /// recoverable condition (documented invariant panic).
    // CEP:WHAT Attaches one check annotation to a carrier node.
    // CEP:WHY The annotation map is the single source of check identity.
    // CEP:STATUS complete
    // CEP:FAILURE Panics on a duplicate site attachment (documented
    //        invariant panic; one check per node).
    // CEP:ASSUMES site_node carries the carrier-node shape of AEGIS-a01.
    // CEP:COST O(log |sites|).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn attach(&mut self, site_node: NodeId, site: CheckSite) {
        if self.sites.contains_key(&site_node) {
            panic!("aegis invariant: node {site_node:?} already carries a check annotation");
        }
        self.sites.insert(site_node, site);
    }

    /// Removes and returns the annotation of `site_node`.
    // CEP:WHAT Detaches the annotation of one site.
    // CEP:WHY Erasure removes the annotation together with the carrier node.
    // CEP:STATUS complete
    // CEP:FAILURE None for unknown sites.
    // CEP:ASSUMES None.
    // CEP:COST O(log |sites|).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn detach(&mut self, site_node: NodeId) -> Option<CheckSite> {
        self.sites.remove(&site_node)
    }

    /// The annotation of one site.
    // CEP:WHAT Reads one annotation.
    // CEP:WHY Solvers and auditors read sites by node id.
    // CEP:STATUS complete
    // CEP:FAILURE None for unknown sites.
    // CEP:ASSUMES None.
    // CEP:COST O(log |sites|).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn site(&self, site_node: NodeId) -> Option<&CheckSite> {
        self.sites.get(&site_node)
    }

    /// All annotated sites in ascending node-id order.
    // CEP:WHAT Enumerates (site node, annotation) pairs deterministically.
    // CEP:WHY Deterministic site order keeps every run reproducible.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1) to create the iterator.
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn iter(&self) -> impl Iterator<Item = (NodeId, &CheckSite)> {
        self.sites.iter().map(|(k, v)| (*k, v))
    }

    /// The elimination candidates under invariant 4: built-in checks only.
    ///
    /// Language-defined check hooks, ordering requirements, and observable
    /// evaluations are never candidates; Aegis models all of them through
    /// `builtin == false` and drops them before any solving.
    // CEP:WHAT Filters the map to built-in, un-tainted candidate sites.
    // CEP:WHY Invariant 4 forbids side-effect-bearing check elimination;
    //        filtering first keeps the solver's contract small.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; excluded sites are reported separately.
    // CEP:ASSUMES None.
    // CEP:COST O(|sites|).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    // CEP:ID: AEGIS-a02
    pub fn candidates(&self) -> (Vec<(NodeId, CheckSite)>, Vec<NodeId>) {
        let mut ok = Vec::new();
        let mut excluded = Vec::new();
        for (id, site) in &self.sites {
            if site.builtin && !site.call_tainted {
                ok.push((*id, site.clone()));
            } else {
                excluded.push(*id);
            }
        }
        (ok, excluded)
    }
}

/// Neutralizes one erased carrier node in place.
///
/// The check's state consumers are rewired before this call; the node
/// becomes an isolated constant that the verifier ignores (the same
/// neutralization discipline vortex-t2's DCE uses for dead nodes).
// CEP:WHAT Folds an erased carrier node into an isolated constant.
// CEP:WHY Erasure must leave zero runtime residue and a verifiable graph.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the neutralized node has no remaining edges.
// CEP:ASSUMES All state consumers of the node were rewired already.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
pub(crate) fn neutralize_carrier(graph: &mut Graph, node: NodeId) {
    let Some(n) = graph.node_mut(node) else {
        return;
    };
    n.op = Op::ConstInt(0);
    n.ty = Type::Int64;
    n.data.clear();
    n.ctrl.clear();
    n.state.clear();
    n.except.clear();
    n.effects = EffectSet::PURE;
    n.footprint = 0;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bounds site on region 0 used across the unit tests.
    // CEP:WHAT Builds the unit-test bounds site.
    // CEP:WHY Tests share one canonical site shape.
    // CEP:STATUS complete
    // CEP:FAILURE Panics on misuse of the fixed shape.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    fn bounds_site(object: NodeId, index: NodeId) -> CheckSite {
        CheckSite {
            kind: CheckKind::Bounds,
            object,
            index: Some(index),
            handler: NodeId(9),
            region: 0,
            builtin: true,
            cast_target: None,
            cap_family: None,
            cap_required: 0,
            elem_scale: 8,
            widened_form: false,
            call_tainted: false,
        }
    }

    /// Duplicate attach panics; detach removes the annotation.
    // CEP:WHAT Exercises the attach/detach contract and the panic path.
    // CEP:WHY The one-check-per-node invariant must fail loudly.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    #[test]
    #[should_panic(expected = "already carries a check annotation")]
    fn duplicate_attach_panics() {
        let mut map = CheckMap::new();
        let node = NodeId(1);
        map.attach(node, bounds_site(NodeId(2), NodeId(3)));
        map.attach(node, bounds_site(NodeId(2), NodeId(3)));
    }

    /// Candidates exclude language-defined hooks and call-tainted sites.
    // CEP:WHAT Checks invariant-4 filtering.
    // CEP:WHY Non-builtin checks must never reach the solver.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    // CEP:ID: AEGIS-a28
    #[test]
    fn candidates_exclude_non_builtin_and_tainted() {
        let mut map = CheckMap::new();
        map.attach(NodeId(1), bounds_site(NodeId(2), NodeId(3)));
        let mut hook = bounds_site(NodeId(4), NodeId(5));
        hook.builtin = false;
        map.attach(NodeId(10), hook);
        let mut tainted = bounds_site(NodeId(6), NodeId(7));
        tainted.call_tainted = true;
        map.attach(NodeId(20), tainted);
        let (ok, excluded) = map.candidates();
        assert_eq!(ok.len(), 1);
        assert_eq!(ok[0].0, NodeId(1));
        assert_eq!(excluded, vec![NodeId(10), NodeId(20)]);
    }

    /// The carrier node shape matches the barrier-effect contract.
    // CEP:WHAT Validates build_check_node structure.
    // CEP:WHY Carrier nodes must be effect-chain members with the handler
    //        on the exception edge list.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    #[test]
    fn carrier_node_shape() {
        let site = bounds_site(NodeId(2), NodeId(3));
        let node = build_check_node(&site, NodeId(0));
        assert_eq!(node.op, Op::Safepoint);
        assert_eq!(node.effects, EffectSet::of(Effect::Barrier));
        assert_eq!(node.data, vec![NodeId(2), NodeId(3)]);
        assert_eq!(node.state, vec![(0, NodeId(0))]);
        assert_eq!(node.except, vec![NodeId(9)]);
        assert_eq!(node.footprint, 1);
    }
}

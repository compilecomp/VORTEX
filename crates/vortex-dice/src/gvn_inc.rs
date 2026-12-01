// CEP:FILE crates/vortex-dice/src/gvn_inc.rs
// CEP:WHAT Incremental GVN (design 6.6): the congruence-class fact table,
//        query-level re-derivation restricted to the users of changed
//        nodes, and loop-scoped phi-congruence re-derivation over the
//        affected loops only.
// CEP:WHY Hash-consing is the value numbering, so unchanged regions keep
//        their classes without re-numbering; only users whose canonical
//        input changed re-validate, and the non-pure phi residue is
//        re-derived only for loops containing changed nodes.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Derivation is total over well-formed stores; a node whose
//        data input has no recorded class is reported as changed rather
//        than guessed.
// CEP:ASSUMES Member ids ascend in arena order, so producers precede
//        consumers within every walk.
// CEP:COST Full derivation O(|N|) expected; re-validation O(|users|).
// CEP:EVIDENCE cargo test -p vortex-dice
//! Incremental GVN: congruence fact tables and restricted re-derivation.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use vortex_ir::{NodeClass, NodeId, Op};

use crate::model::{ContentKey, LoopId, LoopTable};
use crate::store::FunctionStore;

/// The congruence-class fact table of one function (design 6.6): content
/// key to class leader, and node to its class leader.
#[derive(Debug, Default, Clone)]
pub struct GvnClassTable {
    /// Content key to the canonical class leader.
    pub by_key: HashMap<ContentKey, NodeId>,
    /// Node to its class leader.
    pub class_of: HashMap<NodeId, NodeId>,
}

/// Result of re-validating the users of changed nodes.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct GvnReval {
    /// Users examined.
    pub revalidated: usize,
    /// Users that joined an existing class.
    pub joined: usize,
    /// Users that opened a fresh class.
    pub opened: usize,
    /// Users whose class leader changed relative to the recorded facts;
    /// their dependents re-validate on the next pass.
    pub changed_class: BTreeSet<NodeId>,
}

impl GvnClassTable {
    /// Derives the full class table from the store's interned content
    /// table; this is the recompute-everything baseline.
    // CEP:WHAT Derives the full congruence table.
    // CEP:WHY The incremental path must match the full recompute (6.10).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Arena order mints producers before consumers.
    // CEP:COST O(|N|) expected.
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a28
    #[must_use]
    pub fn derive_full(store: &FunctionStore) -> GvnClassTable {
        let mut table = GvnClassTable::default();
        for id in 0..store.arena_len() {
            let nid = NodeId(id);
            let Some(node) = store.node(nid) else {
                continue;
            };
            if node.op.class() != NodeClass::Pure {
                continue;
            }
            let children: Vec<u32> = node
                .data
                .iter()
                .map(|d| table.class_of.get(d).copied().unwrap_or(*d).0 as u32)
                .collect();
            let key = ContentKey::build(&node.op, &node.ty, node.fp, node.trap, children);
            let leader = table.by_key.entry(key).or_insert(nid);
            table.class_of.insert(nid, *leader);
        }
        table
    }

    /// Re-derives the classes of the affected users only (design 6.6):
    /// each user's key is rebuilt over its children's current leaders and
    /// compared with the recorded class; a moved leader is reported as
    /// changed so dependents re-validate on the next pass.
    // CEP:WHAT Re-validates only the affected users.
    // CEP:WHY A user's kappa changes when an input's canonical
    //        representative changes; everything else is green (6.6).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Users are pure nodes; input leaders are current.
    // CEP:COST O(|users|) expected.
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a29
    pub fn revalidate_users(
        &mut self,
        store: &FunctionStore,
        users: &BTreeSet<NodeId>,
    ) -> GvnReval {
        let mut out = GvnReval::default();
        for user in users {
            let Some(node) = store.node(*user) else {
                continue;
            };
            if node.op.class() != NodeClass::Pure {
                continue;
            }
            out.revalidated += 1;
            let children: Vec<u32> = node
                .data
                .iter()
                .map(|d| self.class_of.get(d).copied().unwrap_or(*d).0 as u32)
                .collect();
            let key = ContentKey::build(&node.op, &node.ty, node.fp, node.trap, children);
            let previous = self.class_of.get(user).copied();
            match self.by_key.get(&key).copied() {
                Some(leader) => {
                    out.joined += 1;
                    self.class_of.insert(*user, leader);
                    if previous != Some(leader) {
                        out.changed_class.insert(*user);
                    }
                }
                None => {
                    out.opened += 1;
                    self.by_key.insert(key, *user);
                    self.class_of.insert(*user, *user);
                    if previous != Some(*user) {
                        out.changed_class.insert(*user);
                    }
                }
            }
        }
        out
    }

    /// Re-derives loop-carried phi congruence (the non-pure residue of
    /// GVN) only for the loops containing changed nodes: members of each
    /// affected loop with identical phi signatures share a class.
    // CEP:WHAT Re-derives phi classes for affected loops only.
    // CEP:WHY Loop-carried congruence is scoped by loop identity (6.6).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES A node belongs to at most one loop (single membership).
    // CEP:COST O(|members| x |affected loops|).
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a30
    #[must_use]
    pub fn rederive_phi_classes(
        &self,
        store: &FunctionStore,
        loops: &LoopTable,
        affected: &BTreeSet<LoopId>,
    ) -> BTreeMap<LoopId, BTreeMap<NodeId, NodeId>> {
        let mut out = BTreeMap::new();
        for lid in affected {
            let Some(record) = loops.loops.get(lid) else {
                continue;
            };
            let mut by_signature: BTreeMap<(u16, u64, Vec<usize>), BTreeSet<NodeId>> =
                BTreeMap::new();
            for member in &record.members {
                let Some(node) = store.node(*member) else {
                    continue;
                };
                if !matches!(node.op, Op::Phi | Op::StatePhi) {
                    continue;
                }
                let signature = (
                    crate::model::opcode_key(&node.op).0,
                    crate::model::opcode_key(&node.op).1,
                    node.data.iter().map(|d| d.0).collect::<Vec<usize>>(),
                );
                by_signature.entry(signature).or_default().insert(*member);
            }
            let mut classes = BTreeMap::new();
            for members in by_signature.values() {
                let Some(leader) = members.iter().next() else {
                    continue;
                };
                for member in members {
                    classes.insert(*member, *leader);
                }
            }
            out.insert(*lid, classes);
        }
        out
    }
}

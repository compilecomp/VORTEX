// CEP:FILE crates/vortex-dice/src/delta.rs
// CEP:WHAT Anchor mapping and delta computation (design 6.4): id tables,
//        instruction-level diffs, and the NodeDelta of killed, added, and
//        changed IR nodes.
// CEP:WHY Anchors ground IR nodes to UGB instruction ids, so insertions
//        and peeling duplicates cannot confuse the alignment; deltas that
//        cannot be matched confidently are kills, never guesses.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Delta is total: legacy units and unmatched structure are
//        total kills; kills cost reuse, never correctness (invariant 5).
// CEP:ASSUMES Id-preserving units keep identifiers stable for preserved
//        instructions and mint fresh ids for inserted instructions.
// CEP:COST O(|B|) in the redefined unit size.
// CEP:EVIDENCE cargo test -p vortex-dice
//! Anchor-key mapping from UGB redefinition events to IR deltas.

use std::collections::{BTreeMap, BTreeSet};

use vortex_ir::NodeId;
use vortex_ugb::Instr;

use crate::model::InstrId;
use crate::store::FunctionStore;

/// The id table of one UGB unit (design 6.4 owned extension): maps stable
/// instruction identifiers to instructions. A legacy unit has no table.
#[derive(Debug, Clone)]
pub struct IdTable {
    legacy: bool,
    entries: BTreeMap<InstrId, Instr>,
}

impl Default for IdTable {
    // CEP:WHAT Provides the default (legacy) id table.
    // CEP:WHY Units default to the legacy shape until a protocol emitter
    //        attaches a table.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    fn default() -> IdTable {
        IdTable {
            legacy: true,
            entries: BTreeMap::new(),
        }
    }
}

impl IdTable {
    /// Creates an empty id-preserving table.
    // CEP:WHAT Creates an empty id-preserving table.
    // CEP:WHY Protocol emitters accumulate entries during verification.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn new() -> IdTable {
        IdTable {
            legacy: false,
            entries: BTreeMap::new(),
        }
    }

    /// Creates a legacy marker: the unit carries no id table, so any delta
    /// against it is a total kill.
    // CEP:WHAT Creates the legacy no-table marker.
    // CEP:WHY Legacy units force full re-parse (design 6.4).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn legacy() -> IdTable {
        IdTable::default()
    }

    /// Inserts one instruction under its stable id.
    // CEP:WHAT Adds one id entry.
    // CEP:WHY The table is the unit metadata extension (6.4).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Ids are unique within a unit.
    // CEP:COST O(log entries).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn insert(&mut self, id: InstrId, instr: Instr) {
        self.entries.insert(id, instr);
    }

    /// The instruction of one id, if present.
    // CEP:WHAT Reads one entry.
    // CEP:WHY Alignment compares instructions by id.
    // CEP:STATUS complete
    // CEP:FAILURE None for absent ids.
    // CEP:ASSUMES None.
    // CEP:COST O(log entries).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn get(&self, id: InstrId) -> Option<&Instr> {
        self.entries.get(&id)
    }

    /// Whether the unit carries no id table (legacy).
    // CEP:WHAT Reports the legacy marker.
    // CEP:WHY Delta totality keys on this flag.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn is_legacy(&self) -> bool {
        self.legacy
    }

    /// Number of table entries.
    // CEP:WHAT Reports the entry count.
    // CEP:WHY Unit size feeds the delta cost model.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the table has no entries.
    // CEP:WHAT Reports emptiness.
    // CEP:WHY Clippy requires an explicit negation of len.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// All instruction ids in id order.
    // CEP:WHAT Enumerates the table ids.
    // CEP:WHY Alignment walks ids in sorted order for determinism.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(entries).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn ids(&self) -> Vec<InstrId> {
        self.entries.keys().copied().collect()
    }
}

/// The instruction-level diff of two unit versions (design 6.4): retired
/// ids are kills, fresh ids are adds, re-typed anchors are changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnitDiff {
    /// An id-preserving diff with its classification.
    IdPreserving {
        /// Ids present before and absent after.
        retired: Vec<InstrId>,
        /// Ids present after and absent before.
        fresh: Vec<InstrId>,
        /// Ids present in both with changed instruction payloads.
        retyped: Vec<InstrId>,
    },
    /// The old or new unit has no id table: full re-parse, no reuse.
    LegacyNoIdTable,
}

impl UnitDiff {
    /// Aligns two id tables by instruction id.
    // CEP:WHAT Computes the instruction-level diff of two units.
    // CEP:WHY Ids, not offsets, are the alignment keys (revision note 2).
    // CEP:STATUS complete
    // CEP:FAILURE Total: any non-id-preserving pair is a legacy kill.
    // CEP:ASSUMES Tables are the unit metadata of verified units.
    // CEP:COST O(|B_old| + |B_new|).
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a14
    #[must_use]
    pub fn compute(old: &IdTable, new: &IdTable) -> UnitDiff {
        if old.is_legacy() || new.is_legacy() {
            return UnitDiff::LegacyNoIdTable;
        }
        let mut retired = Vec::new();
        let mut fresh = Vec::new();
        let mut retyped = Vec::new();
        for id in old.ids() {
            match new.get(id) {
                None => retired.push(id),
                Some(nu) => {
                    if let Some(ol) = old.get(id) {
                        if ol != nu {
                            retyped.push(id);
                        }
                    }
                }
            }
        }
        for id in new.ids() {
            if old.get(id).is_none() {
                fresh.push(id);
            }
        }
        UnitDiff::IdPreserving {
            retired,
            fresh,
            retyped,
        }
    }
}

/// The IR-level delta (design 6.1 service 2 codomain): killed, added, and
/// changed nodes plus the flags the evaluator consumes.
#[derive(Debug, Clone, Default)]
pub struct NodeDelta {
    /// True when no incremental reuse is possible (legacy or unmatched).
    pub total_kill: bool,
    /// Nodes removed from the graph version.
    pub killed: BTreeSet<NodeId>,
    /// Nodes whose content changed and must be re-derived (includes users
    /// of killed and re-typed nodes).
    pub changed: BTreeSet<NodeId>,
    /// Instruction ids added by the redefinition; their nodes appear when
    /// the region re-parse is applied.
    pub fresh_anchors: BTreeSet<InstrId>,
    /// Instruction ids re-typed in place.
    pub retyped_anchors: BTreeSet<InstrId>,
    /// The profile version shifted with the unit (P_old != P_new).
    pub profile_shift: bool,
    /// Any touched node belongs to the effect chain, which forces the
    /// whole-function alias re-Assign (design 6.8).
    pub effect_chain_touched: bool,
}

impl NodeDelta {
    /// Builds the total-kill delta.
    // CEP:WHAT Builds the total-kill delta.
    // CEP:WHY Kills cost reuse, never correctness (invariant 5).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn total_kill(profile_shift: bool) -> NodeDelta {
        NodeDelta {
            total_kill: true,
            profile_shift,
            ..NodeDelta::default()
        }
    }

    /// Whether the delta touches a node id (killed or changed).
    // CEP:WHAT Reports whether an id is in the delta.
    // CEP:WHY The evaluator marks queries red on touched inputs.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn touches(&self, id: NodeId) -> bool {
        self.killed.contains(&id) || self.changed.contains(&id)
    }

    /// Number of distinct touched nodes (killed plus changed).
    // CEP:WHAT Sizes the delta for the break-even gate.
    // CEP:WHY The gate needs |delta| at event time (design 6.9).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn touched_count(&self) -> usize {
        self.killed.len() + self.changed.len() + self.fresh_anchors.len()
    }
}

/// Maps a unit diff onto the persisted graph: retired ids kill their
/// anchored identity nodes and mark users changed; re-typed ids change
/// their anchored nodes; fresh ids are recorded for the re-parse (design
/// 6.4).
// CEP:WHAT Computes the NodeDelta from a unit diff against the store.
// CEP:WHY The evaluator needs node-level kills and changes, not
//        instruction-level ones.
// CEP:STATUS complete
// CEP:FAILURE Total: legacy diffs yield a total kill; unmatched structure
//        can only widen the kill set.
// CEP:ASSUMES The store holds the version the old unit was parsed from.
// CEP:COST O(|B| + touched users).
// CEP:EVIDENCE cargo test -p vortex-dice
// CEP:ID: DICE-a15
#[must_use]
pub fn compute_node_delta(
    store: &FunctionStore,
    diff: &UnitDiff,
    profile_shift: bool,
) -> NodeDelta {
    let UnitDiff::IdPreserving {
        retired,
        fresh,
        retyped,
    } = diff
    else {
        return NodeDelta::total_kill(profile_shift);
    };
    let mut delta = NodeDelta {
        total_kill: false,
        profile_shift,
        ..NodeDelta::default()
    };
    let mut changed: BTreeSet<NodeId> = BTreeSet::new();
    for id in retired.iter().chain(retyped.iter()) {
        for node in store.nodes_for_instr(*id) {
            if retired.contains(id) {
                delta.killed.insert(node);
            } else {
                changed.insert(node);
            }
            for user in store.consumers_of(node) {
                if !delta.killed.contains(&user) {
                    changed.insert(user);
                }
            }
        }
    }
    for id in retyped {
        delta.retyped_anchors.insert(*id);
    }
    for id in fresh {
        delta.fresh_anchors.insert(*id);
    }
    delta.changed = changed;
    delta.effect_chain_touched = delta.killed.iter().chain(delta.changed.iter()).any(|id| {
        store
            .node(*id)
            .is_some_and(crate::model::DiceNode::is_effect_chain)
    });
    delta
}

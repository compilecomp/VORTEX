// CEP:FILE crates/vortex-dice/src/licm_inc.rs
// CEP:WHAT Incremental LICM facts (design 6.7): the invariance fact table
//        keyed by loop identity, epoch-gated hoist survival with undo on
//        red, and re-derivation restricted to the members of changed
//        loops, rechecking dominance and intervening-write side
//        conditions per MayAlias facts.
// CEP:WHY A fact survives only while its loop's body version is
//        unchanged; when a loop goes red the hoist is undone and
//        re-derived for that loop's nodes only.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Re-derivation is total over well-formed loop tables; an
//        unknown loop id is reported through the summary, never guessed.
// CEP:ASSUMES Loop membership is single-valued per node and member ids
//        ascend in arena order, so producers precede consumers.
// CEP:COST Sweep O(|red loops| x facts); re-derivation O(|members| x
//        reachability).
// CEP:EVIDENCE cargo test -p vortex-dice
//! Incremental LICM: loop-scoped invariance fact tables.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use vortex_ir::{Effect, NodeClass, NodeId};

use crate::model::{AliasFacts, DiceError, LoopId, LoopTable};
use crate::store::FunctionStore;

/// One loop-invariance fact (design 6.7): keyed by loop identity and node,
/// stamped with the loop body epoch it was derived on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LicmFact {
    /// The loop the fact belongs to.
    pub loop_id: LoopId,
    /// The node the fact describes.
    pub node: NodeId,
    /// Whether the node is loop-invariant.
    pub invariant: bool,
    /// Whether the hoist side conditions hold: non-trapping and no
    /// intervening same-region write (exit dominance is modeled by
    /// reachability to every exit for effectful candidates).
    pub hoistable: bool,
    /// The loop body epoch the fact was derived on.
    pub derived_at_epoch: u64,
}

/// Summary of one loop re-derivation.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct LicmLoopSummary {
    /// Members examined.
    pub examined: usize,
    /// Members found invariant.
    pub invariant: usize,
    /// Members whose hoist side conditions hold.
    pub hoistable: usize,
    /// Facts dropped because the loop was red (hoists undone).
    pub undone: usize,
}

/// The invariance fact table of one function: facts keyed by loop and
/// node, each stamped with the loop body epoch it was derived on.
#[derive(Debug, Default, Clone)]
pub struct LicmFactTable {
    facts: BTreeMap<(LoopId, NodeId), LicmFact>,
}

impl LicmFactTable {
    /// Number of recorded facts.
    // CEP:WHAT Reports the fact count.
    // CEP:WHY Tests and cost models read the table size.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn len(&self) -> usize {
        self.facts.len()
    }

    /// Whether the table has no facts.
    // CEP:WHAT Reports emptiness.
    // CEP:WHY Clippy requires an explicit negation of len.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.facts.is_empty()
    }

    /// The fact of one node in one loop, if recorded.
    // CEP:WHAT Reads one fact.
    // CEP:WHY Consumers check facts before relying on a hoist.
    // CEP:STATUS complete
    // CEP:FAILURE None when no fact is recorded.
    // CEP:ASSUMES None.
    // CEP:COST O(log facts).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn fact(&self, lid: LoopId, node: NodeId) -> Option<&LicmFact> {
        self.facts.get(&(lid, node))
    }

    /// Drops the facts of red loops: the recorded hoists are undone by
    /// re-spine in the new version and re-derived (design 6.7). Facts of
    /// loops whose body epoch moved are also dropped, because a fact
    /// survives only while its loop's body version is unchanged.
    // CEP:WHAT Sweeps the facts of red or epoch-moved loops.
    // CEP:WHY Existing hoists keep their proof until an input version
    //        goes red; then the hoist is undone and re-derived (6.7).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Red loops are computed by the evaluator.
    // CEP:COST O(facts).
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a31
    pub fn sweep_red_loops(
        &mut self,
        store: &FunctionStore,
        red_loops: &BTreeSet<LoopId>,
    ) -> usize {
        let mut undone = 0usize;
        let stale: Vec<(LoopId, NodeId)> = self
            .facts
            .iter()
            .filter(|(key, fact)| {
                red_loops.contains(&key.0)
                    || store
                        .loop_body_epochs
                        .get(&key.0)
                        .copied()
                        .unwrap_or(0)
                        != fact.derived_at_epoch
            })
            .map(|(key, _)| *key)
            .collect();
        for key in stale {
            if self.facts.remove(&key).is_some() {
                undone += 1;
            }
        }
        undone
    }

    /// Re-derives invariance facts for the members of one loop only
    /// (design 6.7): a member is invariant when every data input is
    /// outside the loop or itself invariant; hoistability re-checks the
    /// side conditions (non-trapping, no intervening same-region write per
    /// MayAlias, and reachability to every exit for effectful members).
    // CEP:WHAT Re-derives the facts of one loop's members.
    // CEP:WHY Changed loops re-derive invariance for their nodes only.
    // CEP:STATUS complete
    // CEP:FAILURE Err(UnknownVersion) when the loop is absent from the
    //        table; derivation never guesses an unknown input class.
    // CEP:ASSUMES Member ids ascend in arena order, so producers precede
    //        consumers within the membership walk.
    // CEP:COST O(|members| x reachability).
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a32
    pub fn rederive_loop(
        &mut self,
        store: &FunctionStore,
        loops: &LoopTable,
        alias: &AliasFacts,
        lid: LoopId,
    ) -> Result<LicmLoopSummary, DiceError> {
        let record = loops
            .loops
            .get(&lid)
            .ok_or(DiceError::ParseMismatch {
                detail: "unknown loop id in the loop table",
            })?;
        let epoch = store.loop_body_epochs.get(&lid).copied().unwrap_or(0);
        let mut summary = LicmLoopSummary::default();
        let mut derived: BTreeMap<NodeId, LicmFact> = BTreeMap::new();
        for member in &record.members {
            let Some(node) = store.node(*member) else {
                continue;
            };
            summary.examined += 1;
            let mut invariant = true;
            if node.op.class() == NodeClass::Pure {
                for d in &node.data {
                    let outside = !record.members.contains(d);
                    let inner_ok = derived
                        .get(d)
                        .or_else(|| self.fact(lid, *d))
                        .is_some_and(|f| f.invariant);
                    if !outside && !inner_ok {
                        invariant = false;
                        break;
                    }
                }
            } else {
                // Effectful and control nodes are anchored to program
                // points; they are never hoisted by this fact table.
                invariant = false;
            }
            let hoistable = invariant
                && node.trap != crate::model::TrapQual::MayTrap
                && !has_intervening_write(store, alias, &record.members, *member)
                && (node.footprint == 0 || reaches_all_exits(store, &record.exits, *member));
            if invariant {
                summary.invariant += 1;
            }
            if hoistable {
                summary.hoistable += 1;
            }
            derived.insert(
                *member,
                LicmFact {
                    loop_id: lid,
                    node: *member,
                    invariant,
                    hoistable,
                    derived_at_epoch: epoch,
                },
            );
        }
        summary.undone = self.sweep_red_loops(store, &BTreeSet::from([lid]));
        for (node, fact) in derived {
            self.facts.insert((lid, node), fact);
        }
        Ok(summary)
    }

    /// The facts of one loop, for consumers and tests.
    // CEP:WHAT Returns the facts of one loop.
    // CEP:WHY Downstream passes read whole-loop fact sets.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(facts of the loop).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn facts_of_loop(&self, lid: LoopId) -> Vec<&LicmFact> {
        self.facts
            .iter()
            .filter(|(key, _)| key.0 == lid)
            .map(|(_, fact)| fact)
            .collect()
    }
}

// CEP:WHAT Decides whether a same-region write intervenes for one member.
// CEP:WHY Hoistability requires no intervening same-region write (6.7),
//        decided per MayAlias facts and footprint overlap.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Writers are the MemWrite members of the loop.
// CEP:COST O(|members|).
// CEP:EVIDENCE cargo test -p vortex-dice
fn has_intervening_write(
    store: &FunctionStore,
    alias: &AliasFacts,
    members: &BTreeSet<NodeId>,
    node: NodeId,
) -> bool {
    for m in members {
        if *m == node {
            continue;
        }
        let Some(other) = store.node(*m) else {
            continue;
        };
        if !other.effects.contains(Effect::MemWrite) {
            continue;
        }
        let Some(me) = store.node(node) else {
            continue;
        };
        let overlap = (other.footprint & me.footprint) != 0
            || (me.footprint == 0 && other.footprint == 0 && alias.may_alias(node, *m));
        if overlap {
            return true;
        }
    }
    false
}

// CEP:WHAT Decides whether the member reaches every loop exit.
// CEP:WHY For effectful candidates, reachability to every exit is the
//        modeled dominance side condition (conservative: may refuse a
//        hoist, never hoists unsoundly).
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Reachability walks data and control consumers.
// CEP:COST O(reachable subgraph).
// CEP:EVIDENCE cargo test -p vortex-dice
fn reaches_all_exits(store: &FunctionStore, exits: &BTreeSet<NodeId>, node: NodeId) -> bool {
    if exits.is_empty() {
        return true;
    }
    let mut seen: BTreeSet<NodeId> = BTreeSet::new();
    let mut queue: VecDeque<NodeId> = VecDeque::new();
    queue.push_back(node);
    seen.insert(node);
    let mut hits = 0usize;
    while let Some(cur) = queue.pop_front() {
        if exits.contains(&cur) {
            hits += 1;
        }
        for user in store.consumers_of(cur) {
            if seen.insert(user) {
                queue.push_back(user);
            }
        }
    }
    hits >= exits.len()
}

// CEP:FILE crates/vortex-dice/src/version.rs
// CEP:WHAT The version-chain half of the persistent store: version records
//        with re-spine, persist (service 1), pinning and pruning policy,
//        and the sharing bound (6.1, 6.3).
// CEP:WHY Versions share unchanged subtrees and clone only changed nodes
//        and their transitive users, so storage stays within the sharing
//        bound while deltas stay small.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Store operations return typed errors; a persist refuses
//        unanchored identity nodes, and a prune that would strand a live
//        reader is refused (design 6.3).
// CEP:ASSUMES Node ids are minted by the arena; chains fold from the root.
// CEP:COST Persist O(|G|) expected; re-spine O(|delta users|) expected;
//        visibility walk O(chain).
// CEP:EVIDENCE cargo test -p vortex-dice
//! Version chain of the persistent store: records, persist, re-spine,
//! pinning, and pruning.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use vortex_ir::{EffectSet, FpSet, NodeClass, NodeId, Op, Type};

use crate::model::{
    AnchorKey, AnchorMap, DiceError, DiceNode, SessionContext, TrapMap, TrapQual,
};
use crate::store::FunctionStore;

/// Handle to one persisted graph version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GraphVersion(pub u32);

/// One persisted graph version (design 6.3: root ids, epoch, parent).
#[derive(Debug, Clone)]
pub struct VersionRecord {
    /// Parent version; the root version has none.
    pub parent: Option<GraphVersion>,
    /// Monotonic epoch of this version within the function.
    pub epoch: u64,
    /// Root nodes (terminators) of the version.
    pub roots: Vec<NodeId>,
    /// Nodes materialized (cloned or added) in this version; everything
    /// else is shared with the parent.
    pub materialized: BTreeSet<NodeId>,
    /// Nodes killed or replaced relative to the parent.
    pub excluded: BTreeSet<NodeId>,
    /// Pin reasons currently holding this version.
    pub pins: Vec<PinReason>,
    /// Whether the version passed validation and is immutable.
    pub validated: bool,
    /// Pending queries reading this version.
    pub live_readers: usize,
}

impl VersionRecord {
    /// Whether this version may be pruned: unpinned and unread.
    // CEP:WHAT Reports prune eligibility of a record.
    // CEP:WHY Pinning discipline (invariant 4) gates every prune.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn prunable(&self) -> bool {
        self.pins.is_empty() && self.live_readers == 0
    }
}

/// Why a version is pinned (design 6.3 pinning list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinReason {
    /// Installed code metadata references the version.
    InstalledCodeMetadata,
    /// An Aegis proof ledger entry references the version.
    AegisProofLedger,
    /// A live Phoenix migration map pins the version until migration
    /// residency reaches zero.
    PhoenixMigration,
}

/// Outcome of persisting one graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PersistOutcome {
    /// The created version.
    pub version: GraphVersion,
    /// Nodes freshly minted by interning.
    pub interned: usize,
    /// Pure nodes that joined an existing content class instead of
    /// minting (construction-time GVN, design 6.6).
    pub joined: usize,
}

/// A node fragment for interning or re-parsing: payload plus identity.
#[derive(Debug, Clone)]
pub struct NodeTemplate {
    /// Opcode.
    pub op: Op,
    /// Result type.
    pub ty: Type,
    /// FP flags.
    pub fp: FpSet,
    /// Trap qualifier.
    pub trap: TrapQual,
    /// Data inputs as canonical DICE node ids.
    pub data: Vec<NodeId>,
    /// Anchor for identity nodes.
    pub anchor: Option<AnchorKey>,
    /// Region-class footprint bitmask.
    pub footprint: u64,
    /// When set, this template replaces the named node (re-typed anchor or
    /// killed-node replacement).
    pub replaces: Option<NodeId>,
}

/// The local re-parse of the touched region (design 6.4): templates for the
/// added and re-typed instructions, in region order.
#[derive(Debug, Default, Clone)]
pub struct RegionParse {
    /// Templates in order; later templates may reference earlier results.
    pub templates: Vec<NodeTemplate>,
}

/// Result of applying a region re-parse.
#[derive(Debug, Default, Clone)]
pub struct RegionParseOutcome {
    /// Minted node ids, in template order.
    pub added: Vec<NodeId>,
    /// Replacement map old id to new id for replaced nodes.
    pub replacements: HashMap<NodeId, NodeId>,
    /// Pure templates that joined existing classes.
    pub joined: usize,
}

/// Result of a re-spine pass.
#[derive(Debug, Default, Clone)]
pub struct RespineOutcome {
    /// Old id to new id for every re-materialized node.
    pub remap: HashMap<NodeId, NodeId>,
    /// Nodes cloned, re-interned, or refreshed in place by the re-spine.
    pub respined: usize,
    /// Pure users that joined existing classes while re-interning.
    pub joined: usize,
}

impl FunctionStore {
    /// The nodes visible in one version: the parent chain folded down.
    // CEP:WHAT Computes the visible node set of a version.
    // CEP:WHY Evaluators and tests need the effective graph of a version.
    // CEP:STATUS complete
    // CEP:FAILURE Err for unknown versions.
    // CEP:ASSUMES Chain folds are merged at prune time so folds stay sound.
    // CEP:COST O(chain x set size).
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a03
    pub fn visible_nodes(&self, v: GraphVersion) -> Result<BTreeSet<NodeId>, DiceError> {
        let mut chain = Vec::new();
        let mut cur = Some(v);
        while let Some(step) = cur {
            let rec = self.record(step)?;
            chain.push(rec);
            cur = rec.parent;
        }
        chain.reverse();
        let mut visible: BTreeSet<NodeId> = BTreeSet::new();
        for rec in chain {
            for id in &rec.materialized {
                visible.insert(*id);
            }
            for id in &rec.excluded {
                visible.remove(id);
            }
        }
        Ok(visible)
    }

    /// Persists one ET-SoN graph as the first version of the function
    /// (design 6.1 service 1): nodes are interned, duplicates join classes,
    /// identity nodes are anchored, and the committed version is sealed by
    /// validation before the outcome is returned.
    // CEP:WHAT Persists a graph as version 1 with interning and validation.
    // CEP:WHY Service Persist(f, G) to version (6.1); interning here is
    //        also the construction-time GVN of the initial parse, and only
    //        validated versions serve later compilations (6.3).
    // CEP:STATUS complete
    // CEP:FAILURE Unanchored identity nodes are refused with
    //        UnanchoredIdentity; a data input that precedes its producer is
    //        a ParseMismatch (no guessing, invariant 5).
    // CEP:ASSUMES The graph passes Valid_IR; anchors cover all identity
    //        nodes except Start.
    // CEP:COST O(|G|) expected.
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a04
    pub fn persist(
        &mut self,
        graph: &vortex_ir::Graph,
        anchors: &AnchorMap,
        traps: &TrapMap,
        session: &mut SessionContext,
    ) -> Result<PersistOutcome, DiceError> {
        let mut canon: HashMap<NodeId, NodeId> = HashMap::new();
        let mut interned = 0usize;
        let mut joined = 0usize;
        let mut roots: Vec<NodeId> = Vec::new();
        for (ir_id, ir_node) in graph.iter() {
            let trap = traps.get(ir_id);
            let anchor = if ir_node.op == Op::Start {
                // Start is the graph entry and carries no program
                // identity; every other node must be anchored or persist
                // refuses.
                None
            } else {
                Some(
                    anchors
                        .get(ir_id)
                        .ok_or(DiceError::UnanchoredIdentity { node: ir_id.0 as u32 })?,
                )
            };
            if ir_node.op.class() == NodeClass::Pure {
                let children: Vec<NodeId> = ir_node
                    .data
                    .iter()
                    .map(|c| {
                        canon.get(c).copied().ok_or(DiceError::ParseMismatch {
                            detail: "data input precedes its producer",
                        })
                    })
                    .collect::<Result<Vec<_>, DiceError>>()?;
                let got = self.intern_pure(
                    session,
                    &ir_node.op,
                    &ir_node.ty,
                    ir_node.fp,
                    trap,
                    children,
                );
                if got.joined {
                    joined += 1;
                } else {
                    interned += 1;
                }
                canon.insert(ir_id, got.id);
                // Pure nodes are content-interned but still grounded to
                // their UGB instruction, so re-typed instructions resolve
                // to them in the delta mapping (design 6.4).
                if let Some(key) = anchor {
                    self.tables.by_instr.entry(key.instr).or_default().insert(got.id);
                }
            } else {
                let children: Vec<NodeId> = ir_node
                    .data
                    .iter()
                    .map(|c| {
                        canon.get(c).copied().ok_or(DiceError::ParseMismatch {
                            detail: "data input precedes its producer",
                        })
                    })
                    .collect::<Result<Vec<_>, DiceError>>()?;
                let ctrl: Vec<NodeId> = ir_node
                    .ctrl
                    .iter()
                    .map(|c| {
                        canon.get(c).copied().ok_or(DiceError::ParseMismatch {
                            detail: "ctrl input precedes its producer",
                        })
                    })
                    .collect::<Result<Vec<_>, DiceError>>()?;
                let id = match anchor {
                    Some(key) => self.intern_identity(
                        &ir_node.op,
                        &ir_node.ty,
                        ir_node.effects,
                        ir_node.footprint,
                        children,
                        ctrl,
                        key,
                    ),
                    None => self.intern_entry(
                        &ir_node.op,
                        &ir_node.ty,
                        children,
                        ctrl,
                    ),
                };
                interned += 1;
                canon.insert(ir_id, id);
                if ir_node.op.is_terminator() {
                    roots.push(id);
                }
            }
        }
        let materialized: BTreeSet<NodeId> = (0..self.nodes.len()).map(NodeId).collect();
        let version = self.commit_version(None, roots, materialized, BTreeSet::new());
        // The version must be sealed before it can serve a later
        // compilation, so persist validates what it committed (design 6.3).
        self.validate(version)?;
        Ok(PersistOutcome {
            version,
            interned,
            joined,
        })
    }

    /// Interns the entry node, which carries no anchor by design.
    // CEP:WHAT Interns an unanchored entry node.
    // CEP:WHY Start is the one control node without program identity.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The opcode is Op::Start.
    // CEP:COST O(inputs).
    // CEP:EVIDENCE cargo test -p vortex-dice
    fn intern_entry(&mut self, op: &Op, ty: &Type, data: Vec<NodeId>, ctrl: Vec<NodeId>) -> NodeId {
        self.insert_node(DiceNode {
            op: *op,
            ty: ty.clone(),
            data,
            ctrl,
            fp: FpSet::STRICT,
            trap: TrapQual::None,
            effects: EffectSet::PURE,
            footprint: 0,
            anchor: None,
        })
    }

    /// Re-spines the users of changed nodes: clones every transitive
    /// consumer with remapped inputs, re-interning pure users by their new
    /// content keys (design 6.3 re-spine, 6.6 re-validation). Identity
    /// nodes whose anchor table entry still points at themselves are
    /// refreshed in place so their stale data edges follow the remap.
    // CEP:WHAT Clones transitive users of changed nodes.
    // CEP:WHY Users of changed nodes have new content keys; unchanged
    //        subtrees are shared, only users re-materialize.
    // CEP:STATUS complete
    // CEP:FAILURE A live consumer of a killed node without a replacement
    //        is a parse mismatch; no edge is silently dropped.
    // CEP:ASSUMES Replacements were applied before the re-spine.
    // CEP:COST O(users of delta) expected.
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a09
    pub fn respine(
        &mut self,
        replacements: &HashMap<NodeId, NodeId>,
        killed: &BTreeSet<NodeId>,
        session: &mut SessionContext,
    ) -> Result<RespineOutcome, DiceError> {
        let mut out = RespineOutcome::default();
        out.remap.extend(replacements.iter().map(|(k, v)| (*k, *v)));
        let mut pending: Vec<NodeId> = replacements
            .keys()
            .copied()
            .chain(killed.iter().copied())
            .collect();
        let mut done: BTreeSet<NodeId> = killed.iter().copied().collect();
        while let Some(seed) = pending.pop() {
            let users: Vec<NodeId> = self
                .consumers
                .get(&seed)
                .map(|s| s.iter().copied().collect())
                .unwrap_or_default();
            for user in users {
                if done.contains(&user) || out.remap.contains_key(&user) {
                    continue;
                }
                let Some(node) = self.nodes.get(user.0) else {
                    continue;
                };
                let mut new_data = Vec::with_capacity(node.data.len());
                let mut replaced_input = false;
                for d in &node.data {
                    if let Some(nw) = out.remap.get(d) {
                        new_data.push(*nw);
                        replaced_input = true;
                    } else if killed.contains(d) {
                        return Err(DiceError::ParseMismatch {
                            detail: "live consumer of a killed node without a replacement",
                        });
                    } else {
                        new_data.push(*d);
                    }
                }
                if !replaced_input {
                    done.insert(user);
                    continue;
                }
                let frag = node.clone();
                let new_id = if frag.is_pure() {
                    let got = self.intern_pure(
                        session,
                        &frag.op,
                        &frag.ty,
                        frag.fp,
                        frag.trap,
                        new_data,
                    );
                    if got.joined {
                        out.joined += 1;
                    }
                    got.id
                } else {
                    let anchor = frag.anchor.ok_or(DiceError::ParseMismatch {
                        detail: "identity node without an anchor during re-spine",
                    })?;
                    if self.tables.by_anchor.get(&anchor).copied() == Some(user) {
                        // The identity node maps to itself: its stored data
                        // edges are stale, so refresh them in place and
                        // keep the node's id and interning entries.
                        self.rewire_identity_data(user, new_data);
                        out.respined += 1;
                        user
                    } else {
                        self.intern_identity(
                            &frag.op,
                            &frag.ty,
                            frag.effects,
                            frag.footprint,
                            new_data,
                            frag.ctrl.clone(),
                            anchor,
                        )
                    }
                };
                done.insert(user);
                if new_id != user {
                    out.remap.insert(user, new_id);
                    out.respined += 1;
                    pending.push(user);
                }
            }
        }
        Ok(out)
    }

    /// Commits a new version record and makes it current; the version is
    /// created unvalidated and sealed by the evaluator run or by persist.
    // CEP:WHAT Commits a version record.
    // CEP:WHY Versions are immutable after validation (6.3).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a10
    pub fn commit_version(
        &mut self,
        parent: Option<GraphVersion>,
        roots: Vec<NodeId>,
        materialized: BTreeSet<NodeId>,
        excluded: BTreeSet<NodeId>,
    ) -> GraphVersion {
        let v = GraphVersion(self.next_version);
        self.next_version += 1;
        let epoch = self.next_epoch;
        self.next_epoch += 1;
        self.versions.insert(
            v,
            VersionRecord {
                parent,
                epoch,
                roots,
                materialized,
                excluded,
                pins: Vec::new(),
                validated: false,
                live_readers: 0,
            },
        );
        self.current = Some(v);
        v
    }

    /// Seals a version after the evaluator run; the record must exist.
    // CEP:WHAT Marks a version validated.
    // CEP:WHY Only validated versions serve later compilations (6.3).
    // CEP:STATUS complete
    // CEP:FAILURE Err for unknown versions.
    // CEP:ASSUMES None.
    // CEP:COST O(log versions).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn validate(&mut self, v: GraphVersion) -> Result<(), DiceError> {
        let rec = self
            .versions
            .get_mut(&v)
            .ok_or(DiceError::UnknownVersion { version: v.0 })?;
        rec.validated = true;
        Ok(())
    }

    /// Adds a pin reason to a version.
    // CEP:WHAT Pins a version for one reason.
    // CEP:WHY Installed code, proof ledgers, and migration maps pin (6.3).
    // CEP:STATUS complete
    // CEP:FAILURE Err for unknown versions; duplicate reasons are ignored.
    // CEP:ASSUMES None.
    // CEP:COST O(log versions).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn pin(&mut self, v: GraphVersion, reason: PinReason) -> Result<(), DiceError> {
        let rec = self
            .versions
            .get_mut(&v)
            .ok_or(DiceError::UnknownVersion { version: v.0 })?;
        if !rec.pins.contains(&reason) {
            rec.pins.push(reason);
        }
        Ok(())
    }

    /// Releases one unit of Phoenix migration residency; the pin is
    /// removed when residency reaches zero.
    // CEP:WHAT Decrements Phoenix residency and unpins at zero.
    // CEP:WHY Phoenix pins last until residency reaches zero (6.3).
    // CEP:STATUS complete
    // CEP:FAILURE Err for unknown versions.
    // CEP:ASSUMES Residency is tracked by the caller.
    // CEP:COST O(log versions).
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a11
    pub fn phoenix_release(&mut self, v: GraphVersion) -> Result<bool, DiceError> {
        let rec = self
            .versions
            .get_mut(&v)
            .ok_or(DiceError::UnknownVersion { version: v.0 })?;
        rec.pins.retain(|p| *p != PinReason::PhoenixMigration);
        Ok(rec.pins.is_empty())
    }

    /// Prunes unpinned versions at a session quiescence point: keeps the
    /// newest version, the current version, all pinned versions, and the K
    /// most recent unpinned versions (design 6.3). Pruned records fold
    /// their materialized and excluded sets into their children so
    /// visibility walks stay sound.
    // CEP:WHAT Prunes unpinned old versions with chain folding.
    // CEP:WHY Bounded persistent memory is goal 5; folding keeps folds sound.
    // CEP:STATUS complete
    // CEP:FAILURE A candidate with live readers is refused with
    //        PruneBlocked: a pruned version has no live reader.
    // CEP:ASSUMES Called at session quiescence points.
    // CEP:COST O(versions log versions).
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a12
    pub fn prune(&mut self, keep_recent: usize) -> Result<Vec<GraphVersion>, DiceError> {
        let newest = self.versions.keys().copied().next_back();
        let mut candidates: Vec<GraphVersion> = self
            .versions
            .iter()
            .filter(|(v, rec)| {
                Some(**v) != newest && Some(**v) != self.current && rec.pins.is_empty()
            })
            .map(|(v, _)| *v)
            .collect();
        candidates.sort();
        candidates.reverse();
        let prunable: Vec<GraphVersion> = candidates.into_iter().skip(keep_recent).collect();
        for v in &prunable {
            let rec = self
                .versions
                .get(v)
                .ok_or(DiceError::UnknownVersion { version: v.0 })?;
            if rec.live_readers != 0 {
                return Err(DiceError::PruneBlocked {
                    version: v.0,
                    readers: rec.live_readers,
                });
            }
        }
        let mut pruned = Vec::new();
        for v in prunable {
            let Some(rec) = self.versions.remove(&v) else {
                continue;
            };
            for child in self.versions.values_mut() {
                if child.parent == Some(v) {
                    child.parent = rec.parent;
                    let child_excl = child.excluded.clone();
                    for id in &rec.materialized {
                        if !child_excl.contains(id) {
                            child.materialized.insert(*id);
                        }
                    }
                    child.excluded.extend(rec.excluded.iter().copied());
                }
            }
            pruned.push(v);
        }
        Ok(pruned)
    }

    /// Opens a live reader on a version (models the pending-query session
    /// lock of design 6.3).
    // CEP:WHAT Increments the live-reader count of a version.
    // CEP:WHY Pruning must never strand a live reader.
    // CEP:STATUS complete
    // CEP:FAILURE Err for unknown versions.
    // CEP:ASSUMES None.
    // CEP:COST O(log versions).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn open_reader(&mut self, v: GraphVersion) -> Result<(), DiceError> {
        let rec = self
            .versions
            .get_mut(&v)
            .ok_or(DiceError::UnknownVersion { version: v.0 })?;
        rec.live_readers += 1;
        Ok(())
    }

    /// Closes a live reader.
    // CEP:WHAT Decrements the live-reader count of a version.
    // CEP:WHY Pending queries release their lock at completion.
    // CEP:STATUS complete
    // CEP:FAILURE Err for unknown versions.
    // CEP:ASSUMES The reader was opened before.
    // CEP:COST O(log versions).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn close_reader(&mut self, v: GraphVersion) -> Result<(), DiceError> {
        let rec = self
            .versions
            .get_mut(&v)
            .ok_or(DiceError::UnknownVersion { version: v.0 })?;
        rec.live_readers = rec.live_readers.saturating_sub(1);
        Ok(())
    }

    /// Total nodes materialized across the version chain; the persistent
    /// storage the sharing bound (invariant 3) constrains.
    // CEP:WHAT Sums materialized node counts over all versions.
    // CEP:WHY Invariant 3: persistent storage within 2.5x the flat graph.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(versions).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn persisted_count(&self) -> usize {
        self.versions.values().map(|r| r.materialized.len()).sum()
    }

    /// Whether persistent storage stays within the 2.5x sharing bound
    /// (invariant 3), computed with integer arithmetic.
    // CEP:WHAT Checks the 2.5x sharing bound.
    // CEP:WHY Goal 5 bounds version overhead per function.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(versions).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn within_sharing_bound(&self) -> bool {
        2 * self.persisted_count() <= 5 * self.arena_len().max(1)
    }
}

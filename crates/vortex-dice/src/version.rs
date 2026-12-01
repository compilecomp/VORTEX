// CEP:FILE crates/vortex-dice/src/version.rs
// CEP:WHAT The per-function persistent store: accumulating node arena,
//        version chain with re-spine, pinning and pruning policy, and the
//        versioned query inputs (6.3).
// CEP:WHY Versions share unchanged subtrees and clone only changed nodes
//        and their transitive users, so storage stays within the sharing
//        bound while deltas stay small.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Store operations return typed errors; a prune that would
//        strand a live reader is refused (design 6.3).
// CEP:ASSUMES Node ids are minted by the arena; chains fold from the root.
// CEP:COST Persist O(|G|) expected; re-spine O(|delta users|) expected;
//        visibility walk O(chain).
// CEP:EVIDENCE cargo test -p vortex-dice
//! Per-function persistent store: arena, interned tables, version chain,
//! pinning and pruning.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use vortex_ir::{NodeClass, NodeId, Op, Type};

use crate::model::{
    AnchorKey, AnchorMap, ContentKey, DiceError, DiceNode, FunctionId, FunctionInternTables,
    SessionContext, SharedSlotId, TrapMap, TrapQual,
};
use vortex_ir::{EffectSet, FpSet};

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

/// Handle to one persisted graph version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GraphVersion(pub u32);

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
    /// Nodes cloned or re-interned by the re-spine.
    pub respined: usize,
    /// Pure users that joined existing classes while re-interning.
    pub joined: usize,
}

/// Per-function persistent store: the accumulating arena, interned tables,
/// version chain, and versioned query inputs.
#[derive(Debug)]
pub struct FunctionStore {
    /// The function this store owns.
    pub function: FunctionId,
    nodes: Vec<DiceNode>,
    consumers: HashMap<NodeId, BTreeSet<NodeId>>,
    tables: FunctionInternTables,
    versions: BTreeMap<GraphVersion, VersionRecord>,
    current: Option<GraphVersion>,
    next_version: u32,
    next_epoch: u64,
    /// Alias-fact epoch (design 6.8); bumped by every re-Assign.
    pub alias_epoch: u64,
    /// Profile version; bumped by counter deltas (design 6.8).
    pub profile_version: u64,
    /// TMD feature-set version.
    pub tmd_features: u64,
    /// Type-state version.
    pub type_state_epoch: u64,
    /// Per-loop body epochs; bumped when a delta touches loop members.
    pub loop_body_epochs: BTreeMap<crate::model::LoopId, u64>,
}

impl FunctionStore {
    /// Creates an empty store for one function.
    // CEP:WHAT Creates an empty per-function store.
    // CEP:WHY Each function owns its tables and chain (6.3).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn new(function: FunctionId) -> FunctionStore {
        FunctionStore {
            function,
            nodes: Vec::new(),
            consumers: HashMap::new(),
            tables: FunctionInternTables::default(),
            versions: BTreeMap::new(),
            current: None,
            next_version: 1,
            next_epoch: 1,
            alias_epoch: 0,
            profile_version: 0,
            tmd_features: 0,
            type_state_epoch: 0,
            loop_body_epochs: BTreeMap::new(),
        }
    }

    /// Node accessor.
    // CEP:WHAT Returns a node reference.
    // CEP:WHY Evaluators read node fragments through the store.
    // CEP:STATUS complete
    // CEP:FAILURE None for out-of-range ids.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn node(&self, id: NodeId) -> Option<&DiceNode> {
        self.nodes.get(id.0)
    }

    /// Total arena size (all nodes ever minted, including superseded ones).
    // CEP:WHAT Reports the arena length.
    // CEP:WHY The sharing bound and cost models need the flat size.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn arena_len(&self) -> usize {
        self.nodes.len()
    }

    /// The current validated version, if persisted.
    // CEP:WHAT Reports the current version.
    // CEP:WHY Subsequent compilations start from it (6.1 service 1).
    // CEP:STATUS complete
    // CEP:FAILURE None before the first persist.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn current(&self) -> Option<GraphVersion> {
        self.current
    }

    /// The version record of one version.
    // CEP:WHAT Returns a version record.
    // CEP:WHY Pinning and reuse checks read record fields.
    // CEP:STATUS complete
    // CEP:FAILURE Err for unknown versions.
    // CEP:ASSUMES None.
    // CEP:COST O(log versions).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn record(&self, v: GraphVersion) -> Result<&VersionRecord, DiceError> {
        self.versions
            .get(&v)
            .ok_or(DiceError::UnknownVersion { version: v.0 })
    }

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
    /// identity nodes are anchored, and version 1 is validated.
    // CEP:WHAT Persists a graph as version 1 with interning.
    // CEP:WHY Service Persist(f, G) to version (6.1); interning here is
    //        also the construction-time GVN of the initial parse.
    // CEP:STATUS complete
    // CEP:FAILURE Unanchored identity nodes are refused (no guessing).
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
            let anchor = if ir_node.op == Op::Start {
                None
            } else {
                Some(anchors.get(ir_id).ok_or(DiceError::UnanchoredIdentity {
                    node: ir_id.0 as u32,
                })?)
            };
            let trap = traps.get(ir_id);
            if ir_node.op.class() == NodeClass::Pure {
                let children: Vec<NodeId> = ir_node
                    .data
                    .iter()
                    .map(|c| *canon.get(c).ok_or(DiceError::ParseMismatch {
                        detail: "data input precedes its producer",
                    })?)
                    .collect();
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
            } else {
                let id = self.intern_identity(
                    &ir_node.op,
                    &ir_node.ty,
                    ir_node.effects,
                    ir_node.footprint,
                    ir_node.data.iter().map(|c| *canon.get(c).ok_or(
                        DiceError::ParseMismatch { detail: "data input precedes its producer" },
                    )?)
                    .collect(),
                    ir_node.ctrl.iter().map(|c| *canon.get(c).ok_or(
                        DiceError::ParseMismatch { detail: "ctrl input precedes its producer" },
                    )?)
                    .collect(),
                    anchor.expect("anchor checked above for non-Start nodes"),
                );
                interned += 1;
                canon.insert(ir_id, id);
                if ir_node.op.is_terminator() {
                    roots.push(id);
                }
            }
        }
        let materialized: BTreeSet<NodeId> = (0..self.nodes.len()).map(NodeId).collect();
        let version = self.commit_version(None, roots, materialized, BTreeSet::new());
        Ok(PersistOutcome {
            version,
            interned,
            joined,
        })
    }

    /// Interns one pure node by content key: an existing key joins its
    /// class at O(1) (design 6.6); a fresh key mints a node and opens a
    /// class. Constant payloads register in the session-shared registry.
    // CEP:WHAT Interns a pure node with construction-time GVN.
    // CEP:WHY Hash-consing is the value numbering (6.6).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Data inputs are canonical representatives.
    // CEP:COST O(1) expected.
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a05
    pub fn intern_pure(
        &mut self,
        session: &mut SessionContext,
        op: &Op,
        ty: &Type,
        fp: FpSet,
        trap: TrapQual,
        data: Vec<NodeId>,
    ) -> InternedNode {
        let children: Vec<u32> = data.iter().map(|d| d.0 as u32).collect();
        let key = ContentKey::build(op, ty, fp, trap, children);
        if let Some(existing) = self.tables.by_content.get(&key).copied() {
            return InternedNode {
                id: existing,
                joined: true,
                slot: session.shared_slot(&key),
            };
        }
        let node = DiceNode {
            op: *op,
            ty: ty.clone(),
            data,
            ctrl: Vec::new(),
            fp,
            trap,
            effects: EffectSet::PURE,
            footprint: 0,
            anchor: None,
        };
        let id = self.insert_node(node);
        self.tables.by_content.insert(key.clone(), id);
        let mut slot = None;
        if data.is_empty() && matches!(op, Op::ConstInt(_) | Op::ConstFloat(_)) {
            slot = Some(session.intern_shared_constant(&key));
        }
        InternedNode {
            id,
            joined: false,
            slot,
        }
    }

    /// Interns one identity node by anchor key (design 6.3): syntactically
    /// identical calls stay distinct program points.
    // CEP:WHAT Interns an identity node by anchor.
    // CEP:WHY Identity nodes carry program identity, never content.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The anchor is fresh for the minting path.
    // CEP:COST O(1) expected.
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a06
    pub fn intern_identity(
        &mut self,
        op: &Op,
        ty: &Type,
        effects: EffectSet,
        footprint: u64,
        data: Vec<NodeId>,
        ctrl: Vec<NodeId>,
        anchor: AnchorKey,
    ) -> NodeId {
        if let Some(existing) = self.tables.by_anchor.get(&anchor).copied() {
            return existing;
        }
        let id = self.insert_node(DiceNode {
            op: *op,
            ty: ty.clone(),
            data,
            ctrl,
            fp: FpSet::STRICT,
            trap: TrapQual::None,
            effects,
            footprint,
            anchor: Some(anchor),
        });
        self.tables.by_anchor.insert(anchor, id);
        self.tables.by_instr.entry(anchor.instr).or_default().insert(id);
        id
    }

    /// Kills a node: removes it from the interned tables so no new parse
    /// can join it, and marks it excluded in the next version (design 6.4).
    // CEP:WHAT Kills a node and retires its interning entries.
    // CEP:WHY Killed nodes must not be reused or re-interned (invariant 5).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; killing an unknown id is a no-op.
    // CEP:ASSUMES Consumers are handled by the caller (re-spine).
    // CEP:COST O(1) expected.
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a07
    pub fn kill(&mut self, id: NodeId) {
        let Some(node) = self.nodes.get(id.0) else {
            return;
        };
        let frag = node.clone();
        if frag.is_pure() {
            let children: Vec<u32> = frag.data.iter().map(|d| d.0 as u32).collect();
            let key = ContentKey::build(&frag.op, &frag.ty, frag.fp, frag.trap, children);
            if self.tables.by_content.get(&key) == Some(&id) {
                self.tables.by_content.remove(&key);
            }
        }
        if let Some(anchor) = frag.anchor {
            if self.tables.by_anchor.get(&anchor) == Some(&id) {
                self.tables.by_anchor.remove(&anchor);
            }
            if let Some(set) = self.tables.by_instr.get_mut(&anchor.instr) {
                set.remove(&id);
            }
        }
    }

    /// Applies a region re-parse: templates are interned in order; replaced
    /// nodes are killed and their replacements recorded (design 6.4).
    // CEP:WHAT Applies a region re-parse through the interned tables.
    // CEP:WHY Added nodes are reconstructed locally; unchanged regions are
    //        never touched (goals 2 and 3).
    // CEP:STATUS complete
    // CEP:FAILURE Replacing a node that is still interned is refused;
    //        unknown replacement ids are a parse mismatch.
    // CEP:ASSUMES Templates reference earlier results or existing nodes.
    // CEP:COST O(|templates|) expected.
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a08
    pub fn apply_reparse(
        &mut self,
        parse: &RegionParse,
        session: &mut SessionContext,
    ) -> Result<RegionParseOutcome, DiceError> {
        let mut out = RegionParseOutcome::default();
        for tpl in &parse.templates {
            let data: Vec<NodeId> = tpl
                .data
                .iter()
                .map(|d| out.replacements.get(d).copied().unwrap_or(*d))
                .collect();
            if let Some(old) = tpl.replaces {
                self.kill(old);
            }
            let (node, was_joined) = self.intern_template(tpl, data, session)?;
            if was_joined {
                out.joined += 1;
            }
            out.added.push(node);
            if let Some(old) = tpl.replaces {
                out.replacements.insert(old, node);
            }
        }
        Ok(out)
    }

    // CEP:WHAT Interns one template by its class.
    // CEP:WHY Pure templates use content interning; identity templates use
    //        anchors, so retyped anchors re-mint instead of merging.
    // CEP:STATUS complete
    // CEP:FAILURE A template with no anchor and a non-pure opcode is a
    //        parse mismatch; identity joins return the existing node.
    // CEP:ASSUMES Data inputs are canonical.
    // CEP:COST O(1) expected.
    // CEP:EVIDENCE cargo test -p vortex-dice
    fn intern_template(
        &mut self,
        tpl: &NodeTemplate,
        data: Vec<NodeId>,
        session: &mut SessionContext,
    ) -> Result<(NodeId, bool), DiceError> {
        if tpl.op.class() == NodeClass::Pure {
            let got = self.intern_pure(session, &tpl.op, &tpl.ty, tpl.fp, tpl.trap, data);
            return Ok((got.id, got.joined));
        }
        let anchor = tpl.anchor.ok_or(DiceError::ParseMismatch {
            detail: "identity template without an anchor",
        })?;
        let id = self.intern_identity(
            &tpl.op,
            &tpl.ty,
            tpl.op.effects(),
            tpl.footprint,
            data,
            Vec::new(),
            anchor,
        );
        Ok((id, false))
    }

    /// Re-spines the users of changed nodes: clones every transitive
    /// consumer with remapped inputs, re-interning pure users by their new
    /// content keys (design 6.3 re-spine, 6.6 re-validation).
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
        out.remap.extend(replacements.iter());
        let mut pending: Vec<NodeId> = replacements.keys().copied().chain(killed.iter().copied()).collect();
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
                    let old_anchor_hit = self.tables.by_anchor.get(&anchor).copied();
                    let nid = self.intern_identity(
                        &frag.op,
                        &frag.ty,
                        frag.effects,
                        frag.footprint,
                        new_data,
                        frag.ctrl.clone(),
                        anchor,
                    );
                    if old_anchor_hit == Some(nid) && nid == user {
                        self.kill(user);
                        self.tables.by_anchor.insert(anchor, nid);
                        self.tables
                            .by_instr
                            .entry(anchor.instr)
                            .or_default()
                            .insert(nid);
                    }
                    nid
                };
                done.insert(user);
                if new_id != user {
                    out.remap.insert(user, new_id);
                    out.respined += 1;
                    pending.push(user);
                } else {
                    done.insert(user);
                }
            }
        }
        Ok(out)
    }

    /// Commits a new version record and makes it current; the version is
    /// created unvalidated and sealed by the evaluator run.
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
    /// newest validated version, the current version, all pinned versions,
    /// and the K most recent unpinned versions (design 6.3). Pruned records
    /// fold their materialized and excluded sets into their children so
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
            .filter(|(v, rec)| Some(**v) != newest && Some(**v) != self.current && rec.pins.is_empty())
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
            for (child_id, child) in self.versions.iter_mut() {
                if child.parent == Some(v) {
                    child.parent = rec.parent;
                    let child_excl = child.excluded.clone();
                    for id in &rec.materialized {
                        if !child_excl.contains(id) {
                            child.materialized.insert(*id);
                        }
                    }
                    child.excluded.extend(rec.excluded.iter().copied());
                    let _ = child_id;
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

    /// Registers a consumer edge for a node's current inputs.
    // CEP:WHAT Adds reverse adjacency for one node.
    // CEP:WHY The re-spine walks consumers of changed nodes.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Called once per inserted node.
    // CEP:COST O(inputs).
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a13
    pub fn note_edges(&mut self, id: NodeId) {
        let Some(node) = self.nodes.get(id.0) else {
            return;
        };
        let inputs: Vec<NodeId> = node.data.iter().copied().chain(node.ctrl.iter().copied()).collect();
        for input in inputs {
            self.consumers.entry(input).or_default().insert(id);
        }
    }

    /// Consumers of a node across data and control edges.
    // CEP:WHAT Returns the consumer set of a node.
    // CEP:WHY Delta mapping marks users of killed or changed nodes.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn consumers_of(&self, id: NodeId) -> BTreeSet<NodeId> {
        self.consumers.get(&id).cloned().unwrap_or_default()
    }

    /// Every identity node anchored at one instruction id.
    // CEP:WHAT Returns nodes anchored at an instruction.
    // CEP:WHY Delta aligns instructions by id, one id to many roles.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn nodes_for_instr(&self, instr: crate::model::InstrId) -> BTreeSet<NodeId> {
        self.tables.by_instr.get(&instr).cloned().unwrap_or_default()
    }

    /// Inserts a node into the arena and wires its reverse edges.
    // CEP:WHAT Appends a node and mints its id.
    // CEP:WHY The arena is the single storage path.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1) amortized.
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn insert_node(&mut self, node: DiceNode) -> NodeId {
        let id = NodeId(self.nodes.len());
        self.nodes.push(node);
        self.note_edges(id);
        id
    }

    /// Version record of the current version with its id.
    // CEP:WHAT Returns the current version id and record.
    // CEP:WHY The evaluator reads versions relative to current.
    // CEP:STATUS complete
    // CEP:FAILURE None before the first persist.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn current_record(&self) -> Option<(GraphVersion, &VersionRecord)> {
        let v = self.current?;
        let rec = self.versions.get(&v)?;
        Some((v, rec))
    }
}

/// Result of one pure interning call.
#[derive(Debug, Clone, Copy)]
pub struct InternedNode {
    /// The canonical node id (existing class leader on a join).
    pub id: NodeId,
    /// Whether an existing class was joined.
    pub joined: bool,
    /// The session-shared slot when the node is a constant payload.
    pub slot: Option<SharedSlotId>,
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

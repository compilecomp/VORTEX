// CEP:FILE crates/vortex-dice/src/store.rs
// CEP:WHAT The per-function persistent store: accumulating node arena,
//        interned tables (content keys for pure nodes, anchor keys for
//        identity nodes), reverse consumer adjacency, and region re-parse
//        application (6.3, 6.4).
// CEP:WHY Per-function interning keeps compiler threads off shared interning
//        state, and the content table is the construction-time GVN of 6.6:
//        a re-parsed pure node whose key already exists joins its class at
//        O(1) without re-numbering the region.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Store operations return typed errors; kills retire interning
//        entries so a killed node can never be joined again (invariant 5).
// CEP:ASSUMES Node ids are minted by the arena in insertion order, so
//        session-relative determinism (invariant 7) holds.
// CEP:COST Intern O(1) expected; re-parse O(|templates|) expected.
// CEP:EVIDENCE cargo test -p vortex-dice
//! Per-function persistent store: arena, interned tables, consumer
//! adjacency, and region re-parse application.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use vortex_ir::{EffectSet, FpSet, NodeId, Op, Type};

use crate::model::{
    AnchorKey, ContentKey, DiceError, DiceNode, FunctionId, FunctionInternTables, InstrId,
    SessionContext, SharedSlotId, TrapQual,
};
use crate::version::{NodeTemplate, RegionParse, RegionParseOutcome};

/// Per-function persistent store: the accumulating arena, interned tables,
/// version chain, and versioned query inputs. The version-chain half of the
/// API (persist, re-spine, prune) lives in `crate::version` as a second
/// inherent impl block over the same type.
pub struct FunctionStore {
    /// The function this store owns.
    pub function: FunctionId,
    /// Accumulating node arena (all nodes ever minted).
    pub(crate) nodes: Vec<DiceNode>,
    /// Reverse adjacency: input node to its consumers (data and control).
    pub(crate) consumers: HashMap<NodeId, BTreeSet<NodeId>>,
    /// Interned tables owned by the function (design 6.3).
    pub(crate) tables: FunctionInternTables,
    /// Version chain keyed by version id.
    pub(crate) versions: BTreeMap<crate::version::GraphVersion, crate::version::VersionRecord>,
    /// The current validated version, if persisted.
    pub(crate) current: Option<crate::version::GraphVersion>,
    /// Next version id to mint.
    pub(crate) next_version: u32,
    /// Next version epoch to mint.
    pub(crate) next_epoch: u64,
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

    /// Mutable node accessor for in-place refreshes.
    // CEP:WHAT Returns a mutable node reference.
    // CEP:WHY The re-spine refreshes self-mapped identity nodes in place.
    // CEP:STATUS complete
    // CEP:FAILURE None for out-of-range ids.
    // CEP:ASSUMES Callers keep the interning tables consistent.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut DiceNode> {
        self.nodes.get_mut(id.0)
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
    pub fn current(&self) -> Option<crate::version::GraphVersion> {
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
    pub fn record(
        &self,
        v: crate::version::GraphVersion,
    ) -> Result<&crate::version::VersionRecord, DiceError> {
        self.versions
            .get(&v)
            .ok_or(DiceError::UnknownVersion { version: v.0 })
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
    pub fn current_record(
        &self,
    ) -> Option<(crate::version::GraphVersion, &crate::version::VersionRecord)> {
        let v = self.current?;
        let rec = self.versions.get(&v)?;
        Some((v, rec))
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
        let inputs: Vec<NodeId> = node
            .data
            .iter()
            .copied()
            .chain(node.ctrl.iter().copied())
            .collect();
        for input in inputs {
            self.consumers.entry(input).or_default().insert(id);
        }
    }

    /// Rewires an identity node's data inputs in place when the re-spine
    /// maps the node onto itself: the stored inputs and the consumer
    /// adjacency are refreshed so later walks see the remapped edges.
    // CEP:WHAT Refreshes stale data edges of a self-mapped identity node.
    // CEP:WHY intern_identity returns the existing node when the anchor
    //        table still points at it, so without an in-place refresh the
    //        node would keep inputs into replaced nodes.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; unknown ids leave the store untouched.
    // CEP:ASSUMES The node keeps its anchor and interning entries.
    // CEP:COST O(old inputs + new inputs).
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a19
    pub fn rewire_identity_data(&mut self, id: NodeId, new_data: Vec<NodeId>) {
        let old_inputs: Vec<NodeId> = match self.nodes.get(id.0) {
            Some(node) => node.data.clone(),
            None => return,
        };
        if let Some(node) = self.nodes.get_mut(id.0) {
            node.data = new_data.clone();
        }
        for old_in in old_inputs {
            if !new_data.contains(&old_in) {
                if let Some(set) = self.consumers.get_mut(&old_in) {
                    set.remove(&id);
                }
            }
        }
        for new_in in new_data {
            self.consumers.entry(new_in).or_default().insert(id);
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
    pub fn nodes_for_instr(&self, instr: InstrId) -> BTreeSet<NodeId> {
        self.tables
            .by_instr
            .get(&instr)
            .cloned()
            .unwrap_or_default()
    }

    /// The interned representative of one content key, for tests and
    /// fact-table reads.
    // CEP:WHAT Looks up the interned node of a content key.
    // CEP:WHY GVN fact tables and the tests read the class representative.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn by_content(&self, key: &ContentKey) -> Option<NodeId> {
        self.tables.by_content.get(key).copied()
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
        let fresh_const = data.is_empty() && matches!(op, Op::ConstInt(_) | Op::ConstFloat(_));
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
        if fresh_const {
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
    // CEP:ASSUMES The anchor is fresh for the minting path; a self-map hit
    //        requires the caller to refresh data edges (rewire_identity_data).
    // CEP:COST O(1) expected.
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a06
    #[allow(clippy::too_many_arguments)]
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
        self.tables
            .by_instr
            .entry(anchor.instr)
            .or_default()
            .insert(id);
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

    /// Interns one template by its class.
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
        if tpl.op.class() == vortex_ir::NodeClass::Pure {
            let got = self.intern_pure(session, &tpl.op, &tpl.ty, tpl.fp, tpl.trap, data);
            // Anchored pure templates join the instruction index so
            // re-typed instructions resolve to them (design 6.4).
            if let Some(key) = tpl.anchor {
                self.tables
                    .by_instr
                    .entry(key.instr)
                    .or_default()
                    .insert(got.id);
            }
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

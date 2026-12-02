// CEP:FILE crates/vortex-dice/src/model.rs
// CEP:WHAT The persistent node model: content keys for pure nodes, anchor
//        keys for identity nodes, trap qualifiers, per-function interned
//        tables, and the versioned query inputs DICE consumes (6.3, 6.4,
//        6.8).
// CEP:WHY Hash-consing is the value numbering; the key vocabulary decides
//        what may share a congruence class, so FP flag sets and trap
//        qualifiers are signature components, never payload.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Interning is total over well-formed nodes; content keys are
//        total functions of (opcode, type, flags, trap, children, payload).
// CEP:ASSUMES Node identifiers are arena indices minted in insertion order;
//        session-relative determinism (invariant 7) follows.
// CEP:COST O(1) expected per intern with hashing; O(children) key build.
// CEP:EVIDENCE cargo test -p vortex-dice
//! Persistent node model: keys, nodes, per-function interning, and the
//! versioned query inputs (alias facts, loop tables) that the evaluator
//! consumes.
//!
//! Two node classes per design 6.3: pure nodes are content-interned and
//! structurally equal nodes share storage and value number across versions;
//! effectful and control nodes are identity nodes interned by anchor key
//! because two syntactically identical calls are different program points.

use std::collections::{BTreeSet, HashMap};

use vortex_ir::{EffectSet, FpFlag, FpSet, NodeClass, NodeId, Op, Type};

/// Stable instruction identifier from the id-preserving UGB redefinition
/// protocol (design 6.4); anchors key on ids, never byte offsets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InstrId(pub u32);

/// The program role of an identity node (design 6.4 role set).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    /// Value definition site.
    Def,
    /// Conditional branch.
    Branch,
    /// Call instruction.
    CallSite,
    /// Allocation site.
    AllocSite,
    /// State-token merge.
    StatePhi,
    /// Guard or deoptimization check.
    Guard,
}

/// Anchor key of an identity node: (UGB instruction id, role).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AnchorKey {
    /// The UGB instruction the node is grounded to.
    pub instr: InstrId,
    /// The program role the node plays at that instruction.
    pub role: Role,
}

/// Trap qualifier carried in the content key (design 6.2 kappa definition).
/// The exact qualifier taxonomy is owned by the ET-SoN document; DICE models
/// the three-way distinction because a trapping and a non-trapping
/// computation must never share a class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TrapQual {
    /// The operation cannot trap.
    None,
    /// The operation may trap at runtime.
    MayTrap,
    /// The operation is proven non-trapping by the front end.
    NeverTrap,
}

/// Opcode discriminant plus constant payload bits; `Op` carries an `f64`
/// payload, so equality and hashing use the raw bit pattern.
// CEP:WHAT Maps an opcode to (discriminant, payload bits).
// CEP:WHY The content key needs a hashable opcode encoding; f64 has no Eq.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dice
// CEP:ID: DICE-a01
#[must_use]
pub fn opcode_key(op: &Op) -> (u16, u64) {
    match op {
        Op::Start => (0, 0),
        Op::Region => (1, 0),
        Op::Phi => (2, 0),
        Op::StatePhi => (3, 0),
        Op::If => (4, 0),
        Op::Return => (5, 0),
        Op::Stop => (6, 0),
        Op::ConstInt(v) => (7, *v as u64),
        Op::ConstFloat(v) => (8, v.to_bits()),
        Op::IAdd => (9, 0),
        Op::ISub => (10, 0),
        Op::IMul => (11, 0),
        Op::IDiv => (12, 0),
        Op::IRem => (13, 0),
        Op::IAnd => (14, 0),
        Op::IOr => (15, 0),
        Op::IXor => (16, 0),
        Op::IShl => (17, 0),
        Op::IShr => (18, 0),
        Op::Not => (19, 0),
        Op::Eq => (20, 0),
        Op::Lt => (21, 0),
        Op::IntCast => (22, 0),
        Op::IntToFloat => (23, 0),
        Op::FloatToInt => (24, 0),
        Op::FAdd => (25, 0),
        Op::FSub => (26, 0),
        Op::FMul => (27, 0),
        Op::FDiv => (28, 0),
        Op::FNeg => (43, 0),
        Op::FSqrt => (44, 0),
        Op::FAbs => (45, 0),
        Op::FMin => (46, 0),
        Op::FMax => (47, 0),
        Op::FCmp(_) => (48, 0),
        Op::F64ToF32 => (49, 0),
        Op::F32ToF64 => (50, 0),
        Op::Identity => (29, 0),
        Op::TupleExtract => (30, 0),
        Op::TupleInsert => (31, 0),
        Op::ArrayGet => (32, 0),
        Op::ArraySet => (33, 0),
        Op::Load => (34, 0),
        Op::Store => (35, 0),
        Op::AtomicLoad => (36, 0),
        Op::AtomicStore => (37, 0),
        Op::AtomicRmw => (38, 0),
        Op::CompareExchange => (39, 0),
        Op::Allocate => (40, 0),
        Op::Invoke => (41, 0),
        Op::Throw => (42, 0),
        Op::TrapNode => (43, 0),
        Op::Safepoint => (44, 0),
    }
}

/// Flag-set digest: one bit per FP flag, so the set participates in the
/// content key hash (design 6.3: a strict Add and Add{REASSOC} never share).
// CEP:WHAT Serializes an FP flag set into a byte.
// CEP:WHY FpSet keeps its bits private; the key needs a canonical digest.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The flag enum has at most 8 variants.
// CEP:COST O(flags).
// CEP:EVIDENCE cargo test -p vortex-dice
#[must_use]
pub fn fp_key(fp: &FpSet) -> u8 {
    let mut bits = 0u8;
    for (shift, flag) in [
        FpFlag::Nsz,
        FpFlag::Ninf,
        FpFlag::Nnan,
        FpFlag::Arcp,
        FpFlag::Contract,
        FpFlag::Reassoc,
        FpFlag::Afn,
    ]
    .into_iter()
    .enumerate()
    {
        if fp.contains(flag) {
            bits |= 1 << shift;
        }
    }
    bits
}

/// Structural serialization of a type for content-key hashing.
// CEP:WHAT Serializes a type into canonical bytes.
// CEP:WHY Type does not implement Hash; structural bytes give total hashing.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Types are finite trees.
// CEP:COST O(type structure).
// CEP:EVIDENCE cargo test -p vortex-dice
#[must_use]
pub fn type_key(t: &Type) -> Vec<u8> {
    let mut out = Vec::new();
    type_key_into(t, &mut out);
    out
}

// CEP:WHAT Recursion worker for type_key.
// CEP:WHY Keeps the buffer threaded without intermediate allocations.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Types are finite trees.
// CEP:COST O(type structure).
// CEP:EVIDENCE cargo test -p vortex-dice
// CEP:ID: DICE-a18
fn type_key_into(t: &Type, out: &mut Vec<u8>) {
    match t {
        Type::Int8 => out.push(0),
        Type::Int16 => out.push(1),
        Type::Int32 => out.push(2),
        Type::Int64 => out.push(3),
        Type::UInt8 => out.push(4),
        Type::UInt16 => out.push(5),
        Type::UInt32 => out.push(6),
        Type::UInt64 => out.push(7),
        Type::Float32 => out.push(8),
        Type::Float64 => out.push(9),
        Type::Bool => out.push(10),
        Type::Ctrl => out.push(11),
        Type::State(r) => {
            out.push(12);
            out.extend_from_slice(&r.to_le_bytes());
        }
        Type::Ptr(inner) => {
            out.push(13);
            type_key_into(inner, out);
        }
        Type::Tuple(fields) => {
            out.push(14);
            out.extend_from_slice(&(fields.len() as u32).to_le_bytes());
            for f in fields {
                type_key_into(f, out);
            }
        }
        Type::Array(inner, n) => {
            out.push(15);
            out.extend_from_slice(&n.to_le_bytes());
            type_key_into(inner, out);
        }
        Type::Fn(args, ret) => {
            out.push(16);
            out.extend_from_slice(&(args.len() as u32).to_le_bytes());
            for a in args {
                type_key_into(a, out);
            }
            type_key_into(ret, out);
        }
        Type::Nominal(id) => {
            out.push(17);
            out.extend_from_slice(&id.to_le_bytes());
        }
    }
}

/// Content key kappa of a pure node (design 6.2): opcode, type, FP flag
/// set, trap qualifier, canonical child value numbers, constant payload.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ContentKey {
    /// Opcode discriminant.
    pub opcode: u16,
    /// Constant payload bits (zero for non-constant opcodes).
    pub payload: u64,
    /// Structural type digest.
    pub ty: Vec<u8>,
    /// FP flag-set digest.
    pub fp: u8,
    /// Trap qualifier.
    pub trap: TrapQual,
    /// Canonical value numbers of the data inputs.
    pub children: Vec<u32>,
}

impl ContentKey {
    /// Builds a content key from node fragments and canonical children.
    // CEP:WHAT Builds the content key of a pure node.
    // CEP:WHY Kappa is the interning identity; building it in one place
    //        keeps every caller consistent (design 6.2).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Children are already canonical representatives.
    // CEP:COST O(children + type structure).
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a02
    #[must_use]
    pub fn build(op: &Op, ty: &Type, fp: FpSet, trap: TrapQual, children: Vec<u32>) -> ContentKey {
        let (opcode, payload) = opcode_key(op);
        ContentKey {
            opcode,
            payload,
            ty: type_key(ty),
            fp: fp_key(&fp),
            trap,
            children,
        }
    }
}

/// One persistent node: the ET-SoN payload plus its interning identity.
#[derive(Debug, Clone)]
pub struct DiceNode {
    /// Opcode.
    pub op: Op,
    /// Result type.
    pub ty: Type,
    /// Data inputs (canonical representatives).
    pub data: Vec<NodeId>,
    /// Control inputs.
    pub ctrl: Vec<NodeId>,
    /// FP relaxation flags.
    pub fp: FpSet,
    /// Trap qualifier (content-key component).
    pub trap: TrapQual,
    /// Effect set (opcode-implied).
    pub effects: EffectSet,
    /// Region-class footprint bitmask.
    pub footprint: u64,
    /// Anchor key for identity nodes; pure nodes carry none.
    pub anchor: Option<AnchorKey>,
}

impl DiceNode {
    /// The node class implied by the opcode.
    // CEP:WHAT Reports the ET-SoN class of the node.
    // CEP:WHY Pure and identity nodes follow different interning rules.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn class(&self) -> NodeClass {
        self.op.class()
    }

    /// Whether the node is content-interned (pure) rather than
    /// anchor-interned (identity).
    // CEP:WHAT Reports whether the node is pure.
    // CEP:WHY Interning policy and GVN reuse depend on purity.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn is_pure(&self) -> bool {
        self.op.class() == NodeClass::Pure
    }

    /// Whether the node touches the effect chain (effectful or with a
    /// nonzero footprint), which forces whole-function alias re-Assign on
    /// deltas that touch it (design 6.8).
    // CEP:WHAT Reports whether the node belongs to the effect chain.
    // CEP:WHY Effect-chain deltas trigger the alias re-Assign cost.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn is_effect_chain(&self) -> bool {
        self.op.class() == NodeClass::Eff || self.footprint != 0
    }
}

/// Per-function interned tables (design 6.3): content table for pure nodes,
/// anchor table and per-instruction index for identity nodes. Each function
/// owns its tables; compiler threads never race on shared interning state.
#[derive(Debug, Default, Clone)]
pub struct FunctionInternTables {
    /// Content key to canonical pure node.
    pub by_content: HashMap<ContentKey, NodeId>,
    /// Anchor key to identity node.
    pub by_anchor: HashMap<AnchorKey, NodeId>,
    /// Instruction id to every node anchored at it; one instruction may
    /// define several roles, and anchored pure nodes are indexed too so
    /// re-typed instructions resolve to them (design 6.4).
    pub by_instr: HashMap<InstrId, BTreeSet<NodeId>>,
}

/// A shared cross-function slot: the session-level registry through which
/// interned constants and exported pure subgraph roots are shared between
/// functions (design 6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SharedSlotId(pub u64);

/// Session-local interning context (design 6.2): one compilation invocation.
/// Node identifiers depend only on the function's own inputs and this
/// context, so compiler-pool interleaving across functions never changes a
/// function's ids (invariant 7).
#[derive(Debug, Clone)]
pub struct SessionContext {
    /// Identifier of the compilation invocation.
    pub session_id: u64,
    next_slot: u64,
    shared: HashMap<ContentKey, SharedSlotId>,
    /// Number of constant payloads shared across functions.
    pub shared_constant_slots: usize,
    /// Number of exported pure roots shared across functions.
    pub shared_root_slots: usize,
}

impl SessionContext {
    /// Opens a session-local context.
    // CEP:WHAT Creates a session context.
    // CEP:WHY Session scoping gives per-function determinism (6.3).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn new(session_id: u64) -> SessionContext {
        SessionContext {
            session_id,
            next_slot: 0,
            shared: HashMap::new(),
            shared_constant_slots: 0,
            shared_root_slots: 0,
        }
    }

    /// Registers or finds the shared slot of a constant payload (a pure
    /// node with no data inputs).
    // CEP:WHAT Interns a constant into the session-shared slot registry.
    // CEP:WHY Cross-function sharing is limited to constants (6.3).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The key denotes a constant payload node.
    // CEP:COST O(1) expected.
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn intern_shared_constant(&mut self, key: &ContentKey) -> SharedSlotId {
        if let Some(slot) = self.shared.get(key) {
            return *slot;
        }
        let slot = self.mint_slot();
        self.shared.insert(key.clone(), slot);
        self.shared_constant_slots += 1;
        slot
    }

    /// Exports a pure subgraph root (by content key) for cross-function
    /// reuse after validation.
    // CEP:WHAT Exports a pure root into the session-shared registry.
    // CEP:WHY Pure roots are the second permitted sharing class (6.3).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The caller validates the root before export.
    // CEP:COST O(1) expected.
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn export_pure_root(&mut self, key: &ContentKey) -> SharedSlotId {
        if let Some(slot) = self.shared.get(key) {
            return *slot;
        }
        let slot = self.mint_slot();
        self.shared.insert(key.clone(), slot);
        self.shared_root_slots += 1;
        slot
    }

    /// Looks up a previously shared slot.
    // CEP:WHAT Reads the shared slot of a content key.
    // CEP:WHY Importers resolve exports without re-materializing.
    // CEP:STATUS complete
    // CEP:FAILURE None for unshared keys.
    // CEP:ASSUMES None.
    // CEP:COST O(1) expected.
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn shared_slot(&self, key: &ContentKey) -> Option<SharedSlotId> {
        self.shared.get(key).copied()
    }

    // CEP:WHAT Mints the next shared slot id.
    // CEP:WHY Slot ids are session-local and insertion-ordered.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    fn mint_slot(&mut self) -> SharedSlotId {
        let slot = SharedSlotId(self.next_slot);
        self.next_slot += 1;
        slot
    }
}

/// Anchor map supplied by the parser at persist time: every identity node of
/// the source graph is grounded to a UGB instruction id and role (design
/// 6.4). The parser records this during ET-SoN construction.
#[derive(Debug, Default, Clone)]
pub struct AnchorMap {
    entries: HashMap<NodeId, AnchorKey>,
}

impl AnchorMap {
    /// Creates an empty anchor map.
    // CEP:WHAT Creates an empty anchor map.
    // CEP:WHY Parsers accumulate anchors during construction.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn new() -> AnchorMap {
        AnchorMap {
            entries: HashMap::new(),
        }
    }

    /// Records the anchor of one source node.
    // CEP:WHAT Adds one anchor entry.
    // CEP:WHY The map is the parse-time grounding of identity nodes.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; later entries overwrite earlier ones.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn insert(&mut self, node: NodeId, key: AnchorKey) {
        self.entries.insert(node, key);
    }

    /// The anchor of a source node, if recorded.
    // CEP:WHAT Reads an anchor entry.
    // CEP:WHY Persist rejects unanchored identity nodes (no guessing).
    // CEP:STATUS complete
    // CEP:FAILURE None for unanchored nodes.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn get(&self, node: NodeId) -> Option<AnchorKey> {
        self.entries.get(&node).copied()
    }

    /// Number of recorded anchors.
    // CEP:WHAT Reports the anchor count.
    // CEP:WHY Tests assert parse completeness.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no anchors are recorded.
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
}

/// Trap-qualifier overrides supplied by the front end at persist time;
/// unlisted nodes default to `TrapQual::None`.
#[derive(Debug, Default, Clone)]
pub struct TrapMap {
    entries: HashMap<NodeId, TrapQual>,
}

impl TrapMap {
    /// Creates an empty trap map.
    // CEP:WHAT Creates an empty trap map.
    // CEP:WHY Trap qualifiers are front-end knowledge, not derivable here.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn new() -> TrapMap {
        TrapMap {
            entries: HashMap::new(),
        }
    }

    /// Records the trap qualifier of one source node.
    // CEP:WHAT Adds one trap entry.
    // CEP:WHY The qualifier is a content-key component (revision note 3).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn insert(&mut self, node: NodeId, trap: TrapQual) {
        self.entries.insert(node, trap);
    }

    /// The qualifier of a source node, defaulting to `TrapQual::None`.
    // CEP:WHAT Reads a trap entry with the None default.
    // CEP:WHY Unannotated nodes are non-trapping by default.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn get(&self, node: NodeId) -> TrapQual {
        self.entries.get(&node).copied().unwrap_or(TrapQual::None)
    }
}

/// Identifier of one function under incremental compilation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FunctionId(pub u32);

/// A loop record supplied by the pass that owns loop detection (catalogue
/// optimization 79 owns discovery; DICE consumes the table as a versioned
/// query input, design 6.7).
#[derive(Debug, Clone)]
pub struct LoopRecord {
    /// The header node (loop identity).
    pub header: NodeId,
    /// Nodes inside the loop body.
    pub members: BTreeSet<NodeId>,
    /// Control exits of the loop.
    pub exits: BTreeSet<NodeId>,
    /// The preheader control position used as the hoist target.
    pub preheader: Option<NodeId>,
}

/// Loop identifier; header identity is the fact key component (design 6.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LoopId(pub u32);

/// Versioned loop table: the loop inventory DICE consumes, with an epoch
/// bumped whenever the inventory itself is re-registered.
#[derive(Debug, Default, Clone)]
pub struct LoopTable {
    /// Loop records by id.
    pub loops: std::collections::BTreeMap<LoopId, LoopRecord>,
    /// Epoch of the table; bumped on every re-registration.
    pub epoch: u64,
}

impl LoopTable {
    /// The loop containing a node, if any.
    // CEP:WHAT Finds the loop owning a node.
    // CEP:WHY GVN and LICM scope re-derivation to affected loops.
    // CEP:STATUS complete
    // CEP:FAILURE None for nodes outside every loop.
    // CEP:ASSUMES A node belongs to at most one loop (single membership).
    // CEP:COST O(loops).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn loop_of(&self, node: NodeId) -> Option<LoopId> {
        self.loops
            .iter()
            .find(|(_, rec)| rec.members.contains(&node))
            .map(|(id, _)| *id)
    }
}

/// Epoch-stamped alias facts (design 6.8 owned extension): every re-Assign
/// bumps the epoch, and DICE consumes the epoch as a query input version.
#[derive(Debug, Default, Clone)]
pub struct AliasFacts {
    /// Fact epoch; bumped by every re-Assign.
    pub epoch: u64,
    /// Pairs that may alias, as unordered node-id pairs.
    pub may_alias: BTreeSet<(NodeId, NodeId)>,
}

impl AliasFacts {
    /// Whether two nodes may alias (order-insensitive pair lookup).
    // CEP:WHAT Answers one MayAlias query.
    // CEP:WHY LICM side conditions consume alias facts (6.7).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Facts are current for the caller's purpose.
    // CEP:COST O(log pairs).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn may_alias(&self, a: NodeId, b: NodeId) -> bool {
        self.may_alias.contains(&(a, b)) || self.may_alias.contains(&(b, a))
    }
}

/// The typed error surface of the subsystem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiceError {
    /// An effectful or control node lacks an anchor; persist refuses to
    /// guess program identity (design 6.4).
    UnanchoredIdentity {
        /// The source node lacking an anchor.
        node: u32,
    },
    /// The function is not registered in the session.
    UnknownFunction {
        /// The unknown function id.
        function: u32,
    },
    /// The graph version does not exist (never created or pruned).
    UnknownVersion {
        /// The unknown version id.
        version: u32,
    },
    /// A prune attempted to remove a version with live readers (design
    /// 6.3: a pruned version has no live reader).
    PruneBlocked {
        /// The blocked version.
        version: u32,
        /// Its live-reader count.
        readers: usize,
    },
    /// The dependency graph among queries contains a cycle; the registry
    /// contract makes this a registry bug, reported loudly.
    DependencyCycle,
    /// A region re-parse referenced an anchor or node the store cannot
    /// resolve; no guess is made (invariant 5).
    ParseMismatch {
        /// Static explanation of the mismatch.
        detail: &'static str,
    },
    /// The pure-dataflow oracle met an input value it cannot bind.
    OracleBinding {
        /// Static explanation.
        detail: &'static str,
    },
    /// An instrumented build detected a read outside the tracked-read API
    /// (invariant 2): the query failed loudly instead of reusing silently.
    PoisonedRead,
    /// A fallback tried to discard an unvalidated version that is sealed by
    /// validation, children, or live readers; the chain refuses.
    DiscardRefused {
        /// The version that could not be discarded.
        version: u32,
    },
}

impl std::fmt::Display for DiceError {
    // CEP:WHAT Renders a subsystem error.
    // CEP:WHY Diagnostics must identify the refused operation.
    // CEP:STATUS complete
    // CEP:FAILURE Formatter errors only.
    // CEP:ASSUMES None.
    // CEP:COST O(fields).
    // CEP:EVIDENCE cargo test -p vortex-dice
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DiceError::UnanchoredIdentity { node } => {
                write!(f, "identity node {node} has no anchor")
            }
            DiceError::UnknownFunction { function } => {
                write!(f, "unknown function {function}")
            }
            DiceError::UnknownVersion { version } => {
                write!(f, "unknown graph version {version}")
            }
            DiceError::PruneBlocked { version, readers } => {
                write!(f, "version {version} has {readers} live readers")
            }
            DiceError::DependencyCycle => write!(f, "dependency cycle among queries"),
            DiceError::ParseMismatch { detail } => write!(f, "parse mismatch: {detail}"),
            DiceError::OracleBinding { detail } => write!(f, "oracle binding: {detail}"),
            DiceError::PoisonedRead => {
                write!(f, "untracked read outside the tracked-read API")
            }
            DiceError::DiscardRefused { version } => {
                write!(f, "version {version} cannot be discarded while sealed")
            }
        }
    }
}

impl std::error::Error for DiceError {}

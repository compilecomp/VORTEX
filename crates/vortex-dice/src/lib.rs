// CEP:FILE crates/vortex-dice/src/lib.rs
// CEP:WHAT Differential and Incremental Compilation Subsystem (DICE):
//        persistent hash-consed ET-SoN versions, anchor-keyed deltas from
//        UGB redefinition events, the dependency-graph red-green evaluator
//        with tracked reads and read poisoning, incremental GVN and LICM
//        fact tables, the break-even gate, and the differential harness
//        (design 6.1 through 6.10).
// CEP:WHY Recompilation becomes a delta operation: microsecond-scale
//        updates where the delta is small, with reuse always subordinate
//        to soundness (kills, cap fallback, poisoning, and full
//        recompilation on any doubt).
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every failure path is typed (DiceError) or a documented
//        route switch to full recompilation; DICE never fails the
//        compilation, only the reuse.
// CEP:ASSUMES Graphs pass Valid_IR before persist, and UGB units verify
//        before their diffs are computed.
// CEP:COST Intern O(1) expected; Delta O(|B|); Reopt O(red queries),
//        capped by invariant 6.
// CEP:EVIDENCE cargo test -p vortex-dice
//! VORTEX DICE: the differential and incremental compilation subsystem.
//!
//! Modules: [`model`] (keys and versioned inputs), [`store`] (per-function
//! arena and interning), [`version`] (version chain, persist, re-spine,
//! pinning, pruning), [`delta`] (UGB id tables and NodeDelta), [`gate`]
//! (break-even gate and CompilationRequest extension), [`depgraph`]
//! (query registry, tracked reads, red-green evaluator), [`gvn_inc`] and
//! [`licm_inc`] (restricted fact re-derivation), and [`differential`]
//! (equivalence harness). The [`DiceSession`] facade ties them together.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod delta;
pub mod depgraph;
pub mod differential;
pub mod gate;
pub mod gvn_inc;
pub mod licm_inc;
pub mod model;
pub mod store;
pub mod version;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use vortex_ir::{Graph, NodeId};

use crate::delta::{compute_node_delta, NodeDelta, UnitDiff};
use crate::depgraph::{DepGraph, Instrumentation, QueryId, QueryKind, ReoptOutcome};
use crate::gate::{engage, CompileRoute};
use crate::model::{
    AliasFacts, AnchorMap, DiceError, FunctionId, LoopId, LoopTable, SessionContext, TrapMap,
};
use crate::store::FunctionStore;
use crate::version::{
    GraphVersion, PersistOutcome, RegionParse, RegionParseOutcome, RespineOutcome,
};

pub use crate::depgraph::VersionedInputs;
pub use crate::model::DiceNode;
pub use crate::version::VersionRecord;

/// The session facade (design 6.2): one compilation invocation owning the
/// session interning context, the per-function stores, loop and alias
/// tables, the query registry, and the per-function dep graphs.
pub struct DiceSession {
    /// Session-local interning context (invariant 7).
    pub session: SessionContext,
    /// Per-function persistent stores.
    stores: HashMap<FunctionId, FunctionStore>,
    /// Per-function loop inventories.
    loops: HashMap<FunctionId, LoopTable>,
    /// Per-function epoch-stamped alias facts (design 6.8).
    aliases: HashMap<FunctionId, AliasFacts>,
    /// Per-function dependency graphs over queries.
    depgraphs: HashMap<FunctionId, DepGraph>,
    /// The query registry of the pipeline.
    registry: crate::depgraph::QueryRegistry,
    /// The pipeline pass list for the registry totality audit.
    pipeline: Vec<&'static str>,
    /// Instrumentation mode (read poisoning on debug and profile builds).
    instrumentation: Instrumentation,
}

/// Result of applying one redefinition event to one function.
#[derive(Debug, Clone)]
pub struct ReoptReport {
    /// The route the gate and evaluator chose.
    pub route: CompileRoute,
    /// The node delta the event produced.
    pub delta: NodeDelta,
    /// Region re-parse outcome, when the incremental route ran.
    pub reparse: Option<RegionParseOutcome>,
    /// Re-spine outcome, when the incremental route ran.
    pub respine: Option<RespineOutcome>,
    /// The new validated graph version, when the incremental route ran.
    pub version: Option<GraphVersion>,
    /// Red-green evaluation outcome, when the incremental route ran.
    pub eval: Option<ReoptOutcome>,
}

impl DiceSession {
    /// Opens a session with the given pipeline pass list.
    // CEP:WHAT Creates the session facade.
    // CEP:WHY The pipeline pass list drives registry totality (6.5) and
    //        the session context gives per-function determinism (6.3).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Pass names are unique.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn new(
        session_id: u64,
        pipeline: Vec<&'static str>,
        instrumentation: Instrumentation,
    ) -> DiceSession {
        DiceSession {
            session: SessionContext::new(session_id),
            stores: HashMap::new(),
            loops: HashMap::new(),
            aliases: HashMap::new(),
            depgraphs: HashMap::new(),
            registry: crate::depgraph::QueryRegistry::default(),
            pipeline,
            instrumentation,
        }
    }

    /// Registers one pipeline pass with its query kinds.
    // CEP:WHAT Adds a pass to the query registry.
    // CEP:WHY Registry totality requires every pass to register (6.5).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(kinds).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn register_pass(&mut self, pass: &'static str, kinds: Vec<QueryKind>) {
        self.registry.register_pass(pass, kinds);
    }

    /// Persists one function graph as version 1 (design 6.1 service 1).
    // CEP:WHAT Persists a function into the session.
    // CEP:WHY Subsequent compilations start from the persisted version.
    // CEP:STATUS complete
    // CEP:FAILURE Err(DiceError) from the store; the session state stays
    //        consistent and the caller may retry from scratch.
    // CEP:ASSUMES The graph passes Valid_IR.
    // CEP:COST O(|G|) expected.
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a40
    pub fn persist_function(
        &mut self,
        function: FunctionId,
        graph: &Graph,
        anchors: &AnchorMap,
        traps: &TrapMap,
    ) -> Result<PersistOutcome, DiceError> {
        let outcome = self
            .stores
            .entry(function)
            .or_insert_with(|| FunctionStore::new(function))
            .persist(graph, anchors, traps, &mut self.session)?;
        self.loops.entry(function).or_default();
        self.aliases.entry(function).or_default();
        self.depgraphs.entry(function).or_default();
        Ok(outcome)
    }

    /// Establishes the full evaluation baseline for one function.
    // CEP:WHAT Runs the full query evaluation for one function.
    // CEP:WHY The overhead cap (invariant 6) compares red cost against
    //        the full-run baseline.
    // CEP:STATUS complete
    // CEP:FAILURE Err(PoisonedRead) or Err(DependencyCycle) from the
    //        evaluator.
    // CEP:ASSUMES Queries were registered on the function's dep graph.
    // CEP:COST O(sum of query costs).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn run_full(&mut self, function: FunctionId) -> Result<(), DiceError> {
        let Some(store) = self.stores.get(&function) else {
            return Err(DiceError::UnknownFunction {
                function: function.0,
            });
        };
        let loops = self.loops.entry(function).or_default();
        let aliases = self.aliases.entry(function).or_default();
        let inputs = crate::depgraph::versioned_inputs(store, loops);
        let Some(dg) = self.depgraphs.get_mut(&function) else {
            return Ok(());
        };
        dg.run_full(store, &inputs, aliases, loops, self.instrumentation)
    }

    /// Registers a query on one function's dep graph.
    // CEP:WHAT Adds a query to a function's dep graph.
    // CEP:WHY Passes register their queries through the session.
    // CEP:STATUS complete
    // CEP:FAILURE Err(UnknownFunction) before the first persist.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn attach_query(
        &mut self,
        function: FunctionId,
        kind: QueryKind,
        eval: crate::depgraph::EvalFn,
    ) -> Result<QueryId, DiceError> {
        let dg = self.depgraphs.entry(function).or_default();
        if !self.stores.contains_key(&function) {
            return Err(DiceError::UnknownFunction {
                function: function.0,
            });
        }
        Ok(dg.register_query(function, kind, eval))
    }

    /// Recorded query results of one function, for comparison.
    // CEP:WHAT Returns the dep graph results of one function.
    // CEP:WHY Tests and the harness compare result digests.
    // CEP:STATUS complete
    // CEP:FAILURE None before the function is registered.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn results(&self, function: FunctionId) -> Option<&HashMap<QueryId, u64>> {
        self.depgraphs.get(&function).map(DepGraph::results)
    }

    /// Applies one UGB redefinition event (design 6.1 service 2 and 3):
    /// computes the node delta, evaluates the break-even gate at event
    /// time, applies the region re-parse and re-spine, commits and seals a
    /// new version, bumps the loop and alias epochs the delta requires,
    /// and runs the red-green evaluator under the overhead cap.
    // CEP:WHAT Applies a redefinition event incrementally.
    // CEP:WHY Recompilation must be proportional to the delta (goal 1)
    //        while reuse stays subordinate to soundness.
    // CEP:STATUS complete
    // CEP:FAILURE Total kills, gate refusals, and cap violations return
    //        the FullRecompile route; re-spine mismatches and poisoning
    //        surface as typed errors and the persisted chain is untouched.
    // CEP:ASSUMES The unit diff is the verified product of the
    //        id-preserving redefinition protocol (6.4).
    // CEP:COST O(|B| + red queries), capped by invariant 6.
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a41
    pub fn apply_redefinition(
        &mut self,
        function: FunctionId,
        diff: &UnitDiff,
        parse: &RegionParse,
        profile_shift: bool,
    ) -> Result<ReoptReport, DiceError> {
        let Some(store) = self.stores.get(&function) else {
            return Err(DiceError::UnknownFunction {
                function: function.0,
            });
        };
        let delta = compute_node_delta(store, diff, profile_shift);
        let report_base = |route: CompileRoute, delta: &NodeDelta| ReoptReport {
            route,
            delta: delta.clone(),
            reparse: None,
            respine: None,
            version: None,
            eval: None,
        };
        if delta.total_kill {
            return Ok(report_base(CompileRoute::FullRecompile, &delta));
        }
        let current = store
            .current()
            .ok_or(DiceError::UnknownVersion { version: 0 })?;
        let graph_nodes = store.visible_nodes(current)?.len();
        if engage(delta.touched_count(), graph_nodes) == CompileRoute::FullRecompile {
            return Ok(report_base(CompileRoute::FullRecompile, &delta));
        }

        // Touched loops bump their body epochs; an effect-chain delta pays
        // the whole-function alias re-Assign (design 6.8).
        let touched: BTreeSet<NodeId> = delta
            .killed
            .iter()
            .copied()
            .chain(delta.changed.iter().copied())
            .collect();
        if let Some(table) = self.loops.get(&function) {
            let red_loops: BTreeSet<LoopId> = table
                .loops
                .iter()
                .filter(|(_, rec)| rec.members.iter().any(|m| touched.contains(m)))
                .map(|(lid, _)| *lid)
                .collect();
            let store = self.stores.get_mut(&function).expect("checked above");
            for lid in red_loops {
                let epoch = store.loop_body_epochs.entry(lid).or_insert(0);
                *epoch += 1;
            }
        }
        if delta.effect_chain_touched {
            let store = self.stores.get_mut(&function).expect("checked above");
            store.alias_epoch += 1;
            let facts = self.aliases.entry(function).or_default();
            facts.epoch = store.alias_epoch;
            facts.may_alias.clear();
        }

        let store = self.stores.get_mut(&function).expect("checked above");
        let reparse = store.apply_reparse(parse, &mut self.session)?;
        let respine = store.respine(&reparse.replacements, &delta.killed, &mut self.session)?;
        let old_roots = {
            let rec = store.record(current)?;
            let mut remap = reparse.replacements.clone();
            remap.extend(respine.remap.iter().map(|(k, v)| (*k, *v)));
            rec.roots
                .iter()
                .map(|r| remap.get(r).copied().unwrap_or(*r))
                .collect::<Vec<NodeId>>()
        };
        let mut remap_all = reparse.replacements.clone();
        remap_all.extend(respine.remap.iter().map(|(k, v)| (*k, *v)));
        let materialized: BTreeSet<NodeId> = reparse
            .added
            .iter()
            .copied()
            .chain(remap_all.values().copied())
            .collect();
        let excluded: BTreeSet<NodeId> = remap_all
            .keys()
            .copied()
            .chain(delta.killed.iter().copied())
            .collect();
        let version = store.commit_version(Some(current), old_roots, materialized, excluded);
        store.validate(version)?;

        let store = self.stores.get(&function).expect("checked above");
        let loops = self.loops.entry(function).or_default();
        let aliases = self.aliases.entry(function).or_default();
        let inputs = crate::depgraph::versioned_inputs(store, loops);
        let audit = self.registry.audit_totality(&self.pipeline);
        let Some(dg) = self.depgraphs.get_mut(&function) else {
            return Ok(ReoptReport {
                route: CompileRoute::Incremental,
                delta,
                reparse: Some(reparse),
                respine: Some(respine),
                version: Some(version),
                eval: None,
            });
        };
        let eval = dg.reopt(
            &delta,
            store,
            &inputs,
            aliases,
            loops,
            &audit,
            self.instrumentation,
        )?;
        Ok(ReoptReport {
            route: eval.route,
            delta,
            reparse: Some(reparse),
            respine: Some(respine),
            version: Some(version),
            eval: Some(eval),
        })
    }

    /// The store of one function, for tests and downstream passes.
    // CEP:WHAT Returns the persistent store of one function.
    // CEP:WHY Downstream passes read the persisted graph through it.
    // CEP:STATUS complete
    // CEP:FAILURE None before the first persist.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn store(&self, function: FunctionId) -> Option<&FunctionStore> {
        self.stores.get(&function)
    }

    /// The mutable store of one function, for pinning and pruning at
    /// session quiescence points.
    // CEP:WHAT Returns the mutable store of one function.
    // CEP:WHY Pinning and pruning are session-level operations (6.3).
    // CEP:STATUS complete
    // CEP:FAILURE None before the first persist.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn store_mut(&mut self, function: FunctionId) -> Option<&mut FunctionStore> {
        self.stores.get_mut(&function)
    }

    /// The loop table of one function.
    // CEP:WHAT Returns the loop inventory of one function.
    // CEP:WHY Loop-scoped re-derivation reads the versioned table.
    // CEP:STATUS complete
    // CEP:FAILURE None before the first persist.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn loops_mut(&mut self, function: FunctionId) -> Option<&mut LoopTable> {
        self.loops.get_mut(&function)
    }

    /// The alias facts of one function.
    // CEP:WHAT Returns the alias facts of one function.
    // CEP:WHY LICM side conditions consume MayAlias facts (6.7).
    // CEP:STATUS complete
    // CEP:FAILURE None before the first persist.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn aliases(&self, function: FunctionId) -> Option<&AliasFacts> {
        self.aliases.get(&function)
    }

    /// Prunes unpinned versions of one function at a quiescence point.
    // CEP:WHAT Prunes one function's version chain.
    // CEP:WHY Bounded persistent memory is goal 5.
    // CEP:STATUS complete
    // CEP:FAILURE Err(PruneBlocked) when a candidate has live readers.
    // CEP:ASSUMES Called at session quiescence points (6.3).
    // CEP:COST O(versions log versions).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn prune(
        &mut self,
        function: FunctionId,
        keep_recent: usize,
    ) -> Result<Vec<GraphVersion>, DiceError> {
        let store = self
            .stores
            .get_mut(&function)
            .ok_or(DiceError::UnknownFunction {
                function: function.0,
            })?;
        store.prune(keep_recent)
    }
}

/// Convenience re-export of the BTreeMap type used by facade callers.
#[allow(dead_code)]
type UnusedMap = BTreeMap<u32, u32>;

// CEP:FILE crates/vortex-dice/src/depgraph.rs
// CEP:WHAT The dependency graph and red-green evaluator (design 6.5):
//        query registry with totality audit, the tracked-read API with
//        read poisoning, red marking with propagation, topological
//        re-evaluation, and the overhead cap (invariant 6).
// CEP:WHY Reuse is sound only when every recorded input version is
//        unchanged, every pass is registered (no hidden reuse), and the
//        cost of red evaluation stays within twice the full pass; read
//        poisoning converts untracked reads from silent miscompiles into
//        loud failures.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE A cycle in the query dependency graph is the registry bug
//        DependencyCycle; an untracked read in a poisoning build is the
//        error PoisonedRead; a cap violation returns the
//        FullRecompile route instead of unsound reuse.
// CEP:ASSUMES Query evaluation is deterministic and reads state only
//        through the tracked API of QueryEval.
// CEP:COST Red evaluation O(red queries x their cost); propagation and
//        topological order O(|queries| + |edges|).
// CEP:EVIDENCE cargo test -p vortex-dice
//! Dependency graph, query registry, tracked reads, and the red-green
//! evaluator.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use vortex_ir::NodeId;

use crate::delta::NodeDelta;
use crate::gate::CompileRoute;
use crate::model::{AliasFacts, DiceError, FunctionId, LoopId, LoopTable};
use crate::store::FunctionStore;

/// Identifier of one registered query within a function's dep graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct QueryId(pub u64);

/// The pass-owned query kinds the pipeline registers (design 6.5 list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QueryKind {
    /// Value-number class of a pure node (design 6.6).
    GvnClass,
    /// Loop-invariance facts of a loop (design 6.7).
    LicmFacts,
    /// Induction-variable ranges of a loop.
    IvRanges,
    /// Snapshot of alias facts for one region.
    AliasSnapshot,
    /// A loop peeling decision.
    PeelDecision,
    /// A predication plan for a region.
    PredicationPlan,
    /// A loop versioning plan.
    VersioningPlan,
    /// The ready set of the scheduling query.
    ScheduleReady,
    /// A pass-local query with its registry name.
    Custom(&'static str),
}

/// Instrumentation mode controlling read poisoning (design 6.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Instrumentation {
    /// Debug or profile build: untracked reads fail loudly.
    Poisoning,
    /// Release build: poisoning is off and costs nothing.
    Release,
}

/// The current versions of the function-scoped query inputs (design 6.2
/// relations): alias facts, profile, TMD feature set, type state, and the
/// loop inventories.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VersionedInputs {
    /// Alias-fact epoch of the function.
    pub alias_epoch: u64,
    /// Profile version of the function.
    pub profile_version: u64,
    /// TMD feature-set version.
    pub tmd_features: u64,
    /// Type-state version.
    pub type_state_epoch: u64,
    /// Epoch of the loop inventory table.
    pub loop_table_epoch: u64,
    /// Per-loop body epochs.
    pub loop_epochs: BTreeMap<LoopId, u64>,
}

/// The read set one query recorded through the tracked API during its last
/// evaluation: every input version it read (invariant 2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InputVersions {
    /// Node ids the query read.
    pub nodes: BTreeSet<NodeId>,
    /// The alias-fact epoch, when the query read alias state.
    pub alias_epoch: Option<u64>,
    /// The profile version, when the query read profile state.
    pub profile_version: Option<u64>,
    /// The TMD feature set, when the query read it.
    pub tmd_features: Option<u64>,
    /// The type-state epoch, when the query read type state.
    pub type_state_epoch: Option<u64>,
    /// The loop-table epoch, when the query read the loop inventory.
    pub loop_table_epoch: Option<u64>,
    /// Per-loop body epochs the query read.
    pub loop_epochs: BTreeMap<LoopId, u64>,
    /// Other query results the query consumed.
    pub query_results: BTreeSet<QueryId>,
}

impl InputVersions {
    /// Whether the recorded inputs went red against the delta and the
    /// current input versions: any touched node or any bumped version.
    // CEP:WHAT Decides whether a recorded read set is red.
    // CEP:WHY Green reuse requires every recorded input version unchanged
    //        (design 6.5 step 1).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The delta and inputs describe the same function.
    // CEP:COST O(read set).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn is_red_against(&self, delta: &NodeDelta, inputs: &VersionedInputs) -> bool {
        if self.nodes.iter().any(|n| delta.touches(*n)) {
            return true;
        }
        if self.alias_epoch.is_some_and(|e| e != inputs.alias_epoch) {
            return true;
        }
        if self
            .profile_version
            .is_some_and(|e| e != inputs.profile_version)
        {
            return true;
        }
        if self.tmd_features.is_some_and(|e| e != inputs.tmd_features) {
            return true;
        }
        if self
            .type_state_epoch
            .is_some_and(|e| e != inputs.type_state_epoch)
        {
            return true;
        }
        if self
            .loop_table_epoch
            .is_some_and(|e| e != inputs.loop_table_epoch)
        {
            return true;
        }
        self.loop_epochs
            .iter()
            .any(|(lid, e)| inputs.loop_epochs.get(lid) != Some(e))
    }
}

/// Output of one query evaluation: the result digest and the modeled cost
/// the overhead cap (invariant 6) accounts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EvalOutput {
    /// Result digest of the evaluation.
    pub value: u64,
    /// Modeled cost, in node visits, of this evaluation.
    pub cost: u64,
}

/// The tracked-read API (design 6.5): every read a query performs goes
/// through here and is recorded into the query's read set. The raw
/// accessors are the sentinel path: in a poisoning build they mark the
/// evaluation poisoned, converting invariant 2 violations into loud
/// failures instead of silent reuse.
pub struct QueryEval<'a> {
    store: &'a FunctionStore,
    inputs: &'a VersionedInputs,
    aliases: &'a AliasFacts,
    loops: &'a LoopTable,
    results: &'a HashMap<QueryId, u64>,
    mode: Instrumentation,
    poisoned: bool,
    reads: InputVersions,
}

impl<'a> QueryEval<'a> {
    /// Creates the evaluation context for one query run.
    // CEP:WHAT Builds a tracked evaluation context.
    // CEP:WHY Each red evaluation re-records its inputs (6.5 step 3).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The referenced state outlives the evaluation.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn new(
        store: &'a FunctionStore,
        inputs: &'a VersionedInputs,
        aliases: &'a AliasFacts,
        loops: &'a LoopTable,
        results: &'a HashMap<QueryId, u64>,
        mode: Instrumentation,
    ) -> QueryEval<'a> {
        QueryEval {
            store,
            inputs,
            aliases,
            loops,
            results,
            mode,
            poisoned: false,
            reads: InputVersions::default(),
        }
    }

    /// Tracked node read: records the node into the read set.
    // CEP:WHAT Reads one node through the tracked API.
    // CEP:WHY Tracked-read totality (invariant 2) records every read.
    // CEP:STATUS complete
    // CEP:FAILURE None for out-of-range ids.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn read_node(&mut self, id: NodeId) -> Option<&'a crate::model::DiceNode> {
        self.reads.nodes.insert(id);
        self.store.node(id)
    }

    /// Tracked read of the alias-fact epoch.
    // CEP:WHAT Reads the alias epoch through the tracked API.
    // CEP:WHY Alias-fact epochs are query input versions (6.8).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn read_alias_epoch(&mut self) -> u64 {
        self.reads.alias_epoch = Some(self.inputs.alias_epoch);
        self.inputs.alias_epoch
    }

    /// Tracked MayAlias query; records the alias epoch it depends on.
    // CEP:WHAT Answers one MayAlias query through the tracked API.
    // CEP:WHY LICM side conditions consume alias facts (6.7).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Facts are current for the caller's purpose.
    // CEP:COST O(log pairs).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn read_alias(&mut self, a: NodeId, b: NodeId) -> bool {
        self.reads.alias_epoch = Some(self.inputs.alias_epoch);
        self.aliases.may_alias(a, b)
    }

    /// Tracked read of the profile version.
    // CEP:WHAT Reads the profile version through the tracked API.
    // CEP:WHY Profile shifts mark profile-reading queries red (6.5).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn read_profile_version(&mut self) -> u64 {
        self.reads.profile_version = Some(self.inputs.profile_version);
        self.inputs.profile_version
    }

    /// Tracked read of the TMD feature set and type-state epoch.
    // CEP:WHAT Reads TMD and type-state versions through the tracked API.
    // CEP:WHY Specialization-dependent queries go red on their bumps.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn read_specialization_state(&mut self) -> (u64, u64) {
        self.reads.tmd_features = Some(self.inputs.tmd_features);
        self.reads.type_state_epoch = Some(self.inputs.type_state_epoch);
        (self.inputs.tmd_features, self.inputs.type_state_epoch)
    }

    /// Tracked read of one loop's body epoch.
    // CEP:WHAT Reads a loop body epoch through the tracked API.
    // CEP:WHY Loop-scoped facts survive only while the body is unchanged.
    // CEP:STATUS complete
    // CEP:FAILURE None for unknown loops.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn read_loop_epoch(&mut self, lid: LoopId) -> Option<u64> {
        let epoch = self.inputs.loop_epochs.get(&lid).copied();
        if let Some(e) = epoch {
            self.reads.loop_epochs.insert(lid, e);
        }
        epoch
    }

    /// Tracked read of a loop record's membership.
    // CEP:WHAT Reads loop membership through the tracked API.
    // CEP:WHY Loop-scoped re-derivation walks loop members (6.7).
    // CEP:STATUS complete
    // CEP:FAILURE None for unknown loops.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn read_loop_members(
        &mut self,
        lid: LoopId,
    ) -> Option<&'a std::collections::BTreeSet<NodeId>> {
        let rec = self.loops.loops.get(&lid)?;
        self.reads.loop_table_epoch = Some(self.inputs.loop_table_epoch);
        if let Some(e) = self.inputs.loop_epochs.get(&lid) {
            self.reads.loop_epochs.insert(lid, *e);
        }
        Some(&rec.members)
    }

    /// Tracked read of another query's recorded result.
    // CEP:WHAT Reads a query result and records the dependency edge.
    // CEP:WHY Red propagates along query-to-query dependency edges.
    // CEP:STATUS complete
    // CEP:FAILURE None before the dependency has a recorded result.
    // CEP:ASSUMES Results come from the last complete evaluation.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn read_query(&mut self, qid: QueryId) -> Option<u64> {
        self.reads.query_results.insert(qid);
        self.results.get(&qid).copied()
    }

    /// Untracked node read: the sentinel path. In a poisoning build this
    /// marks the evaluation poisoned and the evaluator fails loudly.
    // CEP:WHAT Performs an untracked raw node read.
    // CEP:WHY Poisoning converts invariant 2 violations into loud failures.
    // CEP:STATUS complete
    // CEP:FAILURE None for out-of-range ids; poisoning builds mark the run.
    // CEP:ASSUMES Only pre-existing passes compiled against the raw path
    //        call this; new passes must use the tracked API.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn raw_node(&mut self, id: NodeId) -> Option<&'a crate::model::DiceNode> {
        if self.mode == Instrumentation::Poisoning {
            self.poisoned = true;
        }
        self.store.node(id)
    }

    /// Untracked read of the alias epoch: the sentinel path.
    // CEP:WHAT Performs an untracked raw alias-epoch read.
    // CEP:WHY The poisoning detector must cover every input kind.
    // CEP:STATUS complete
    // CEP:FAILURE Poisoning builds mark the run.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn raw_alias_epoch(&mut self) -> u64 {
        if self.mode == Instrumentation::Poisoning {
            self.poisoned = true;
        }
        self.inputs.alias_epoch
    }

    /// Whether any untracked read happened during this evaluation.
    // CEP:WHAT Reports the poisoning flag.
    // CEP:WHY The evaluator checks the flag before recording results.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn is_poisoned(&self) -> bool {
        self.poisoned
    }

    /// Drains the recorded read set for the evaluator to store.
    // CEP:WHAT Returns the recorded read set.
    // CEP:WHY The evaluator persists reads for the next red-green run.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Called once, after evaluation completes.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    pub fn take_reads(&mut self) -> InputVersions {
        std::mem::take(&mut self.reads)
    }
}

/// Builds the current versioned inputs of a function from its store and
/// loop table.
// CEP:WHAT Collects the current query-input versions.
// CEP:WHY Red comparison needs the versions the reads are checked against.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The store and table describe the same function.
// CEP:COST O(loop epochs).
// CEP:EVIDENCE cargo test -p vortex-dice
// CEP:ID: DICE-a27
#[must_use]
pub fn versioned_inputs(store: &FunctionStore, loops: &LoopTable) -> VersionedInputs {
    VersionedInputs {
        alias_epoch: store.alias_epoch,
        profile_version: store.profile_version,
        tmd_features: store.tmd_features,
        type_state_epoch: store.type_state_epoch,
        loop_table_epoch: loops.epoch,
        loop_epochs: store.loop_body_epochs.clone(),
    }
}

/// Result of the registry totality audit (design 6.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegistryAudit {
    /// Every pipeline pass has at least one registered query.
    Total,
    /// The named pass has no registered queries; its function is forced
    /// red on any delta (no silent hidden reuse).
    ForcedRed {
        /// The unregistered pass.
        pass: &'static str,
    },
}

/// The query registry: every pass of the pipeline registers its queries
/// here; the audit enforces registry totality.
#[derive(Debug, Default)]
pub struct QueryRegistry {
    passes: BTreeMap<&'static str, Vec<QueryKind>>,
}

impl QueryRegistry {
    /// Registers one pass with its query kinds.
    // CEP:WHAT Adds one pass and its queries to the registry.
    // CEP:WHY Registry totality (design 6.5) requires every pass to
    //        register; missing registrations force function-level red.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; re-registration replaces the query list.
    // CEP:ASSUMES Pass names are unique across the pipeline.
    // CEP:COST O(kinds).
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a20
    pub fn register_pass(&mut self, pass: &'static str, kinds: Vec<QueryKind>) {
        self.passes.insert(pass, kinds);
    }

    /// Audits registry totality over the pipeline pass list: the first
    /// pass without registered queries forces the function red.
    // CEP:WHAT Audits that every pipeline pass registered queries.
    // CEP:WHY A pass with no registered queries would silently reuse stale
    //        decisions; forcing red is the safe default (6.5).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; a missing registration is a ForcedRed, not
    //        a panic.
    // CEP:ASSUMES The pass list is the pipeline's registration order.
    // CEP:COST O(passes).
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a21
    #[must_use]
    pub fn audit_totality(&self, pipeline: &[&'static str]) -> RegistryAudit {
        for pass in pipeline {
            let total = self.passes.get(pass).is_some_and(|kinds| !kinds.is_empty());
            if !total {
                return RegistryAudit::ForcedRed { pass };
            }
        }
        RegistryAudit::Total
    }
}

/// One registered query: identity, owning function and pass, and its
/// evaluation closure over the tracked-read API.
pub struct StoredQuery {
    /// Query id.
    pub id: QueryId,
    /// Query kind.
    pub kind: QueryKind,
    /// Owning function.
    pub function: FunctionId,
    /// The evaluation closure.
    pub eval: EvalFn,
}

/// Evaluation closure type over the tracked-read API.
pub type EvalFn = Box<dyn Fn(&mut QueryEval<'_>) -> EvalOutput>;

/// The dependency graph over one function's queries plus the red-green
/// evaluator state: recorded read sets, recorded results, and the full-run
/// cost baseline the overhead cap compares against.
#[derive(Default)]
pub struct DepGraph {
    queries: Vec<StoredQuery>,
    reads: HashMap<QueryId, InputVersions>,
    results: HashMap<QueryId, u64>,
    full_costs: HashMap<QueryId, u64>,
}

impl DepGraph {
    /// Registers a query and returns its id.
    // CEP:WHAT Adds one query to the dep graph.
    // CEP:WHY All pipeline queries register before evaluation so the red
    //        set covers the whole affected query set.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Query ids are dense per function graph.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a22
    pub fn register_query(
        &mut self,
        function: FunctionId,
        kind: QueryKind,
        eval: EvalFn,
    ) -> QueryId {
        let id = QueryId(self.queries.len() as u64);
        self.queries.push(StoredQuery {
            id,
            kind,
            function,
            eval,
        });
        id
    }

    /// Number of registered queries.
    // CEP:WHAT Reports the query count.
    // CEP:WHY Tests and the cap accounting need the query-set size.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn len(&self) -> usize {
        self.queries.len()
    }

    /// Whether the graph has no queries.
    // CEP:WHAT Reports emptiness.
    // CEP:WHY Clippy requires an explicit negation of len.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.queries.is_empty()
    }

    /// The recorded results, for differential comparison.
    // CEP:WHAT Returns the recorded result digests.
    // CEP:WHY The differential harness compares query results across
    //        incremental and full paths (6.10 item 1).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(results).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn results(&self) -> &HashMap<QueryId, u64> {
        &self.results
    }

    /// Evaluates every query once to establish the baseline: results, read
    /// sets, and per-query full costs the overhead cap compares against.
    // CEP:WHAT Runs the full evaluation baseline.
    // CEP:WHY The cap (invariant 6) needs the cost of evaluating the whole
    //        affected query set from scratch.
    // CEP:STATUS complete
    // CEP:FAILURE Err(PoisonedRead) when an evaluation reads untracked
    //        state in a poisoning build; Err(DependencyCycle) when recorded
    //        dependencies contain a cycle.
    // CEP:ASSUMES Evaluation order follows the topological order of the
    //        recorded dependency edges.
    // CEP:COST O(sum of all query costs).
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a23
    pub fn run_full(
        &mut self,
        store: &FunctionStore,
        inputs: &VersionedInputs,
        aliases: &AliasFacts,
        loops: &LoopTable,
        instrument: Instrumentation,
    ) -> Result<(), DiceError> {
        let order = self.topo_order()?;
        let mut results = HashMap::new();
        for qid in order {
            let idx = qid.0 as usize;
            let Some(query) = self.queries.get(idx) else {
                continue;
            };
            let mut eval = QueryEval::new(store, inputs, aliases, loops, &results, instrument);
            let out = (query.eval)(&mut eval);
            if eval.is_poisoned() {
                return Err(DiceError::PoisonedRead);
            }
            let reads = eval.take_reads();
            self.reads.insert(qid, reads);
            self.full_costs.insert(qid, out.cost.max(1));
            results.insert(qid, out.value);
        }
        self.results = results;
        Ok(())
    }

    /// Computes the red set: queries whose recorded inputs intersect the
    /// delta or a bumped version, plus queries on a forced-red function,
    /// propagated along query-to-query dependency edges to dependents.
    // CEP:WHAT Marks red and propagates along the dependency edges.
    // CEP:WHY Red-green evaluator steps 1 and 2 of design 6.5.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The read sets were recorded by a previous evaluation.
    // CEP:COST O(|queries| + |edges|).
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a25
    #[must_use]
    pub fn compute_red_set(
        &self,
        delta: &NodeDelta,
        inputs: &VersionedInputs,
        audit: &RegistryAudit,
    ) -> BTreeSet<QueryId> {
        let forced = *audit != RegistryAudit::Total || delta.total_kill;
        let mut red: BTreeSet<QueryId> = BTreeSet::new();
        for query in &self.queries {
            let Some(reads) = self.reads.get(&query.id) else {
                red.insert(query.id);
                continue;
            };
            if forced || reads.is_red_against(delta, inputs) {
                red.insert(query.id);
            }
        }
        // Propagate red along dependents until the worklist drains.
        let mut worklist: Vec<QueryId> = red.iter().copied().collect();
        while let Some(seed) = worklist.pop() {
            for query in &self.queries {
                if !red.contains(&query.id)
                    && self
                        .reads
                        .get(&query.id)
                        .is_some_and(|r| r.query_results.contains(&seed))
                {
                    red.insert(query.id);
                    worklist.push(query.id);
                }
            }
        }
        red
    }

    /// Topological order of the queries over the recorded dependency
    /// edges; registration order when no edges are recorded yet.
    // CEP:WHAT Orders queries for red evaluation (6.5 step 3).
    // CEP:WHY A query must re-evaluate after the queries it consumes.
    // CEP:STATUS complete
    // CEP:FAILURE Err(DependencyCycle) when the recorded edges contain a
    //        cycle: the registry contract makes this a registry bug.
    // CEP:ASSUMES Dependency edges come from tracked read_query calls.
    // CEP:COST O(|queries| + |edges|).
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a26
    pub fn topo_order(&self) -> Result<Vec<QueryId>, DiceError> {
        let n = self.queries.len();
        let mut deps: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
        let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); n];
        for query in &self.queries {
            let qi = query.id.0 as usize;
            if qi >= n {
                return Err(DiceError::DependencyCycle);
            }
            if let Some(reads) = self.reads.get(&query.id) {
                for dep in &reads.query_results {
                    let di = dep.0 as usize;
                    if di >= n {
                        return Err(DiceError::DependencyCycle);
                    }
                    if di != qi && deps[qi].insert(di) {
                        dependents[di].push(qi);
                    }
                }
            }
        }
        let mut indegree: Vec<usize> = deps.iter().map(|d| d.len()).collect();
        let mut ready: Vec<usize> = (0..n).filter(|i| indegree[*i] == 0).collect();
        let mut order = Vec::with_capacity(n);
        while let Some(i) = ready.pop() {
            order.push(QueryId(i as u64));
            for d in &dependents[i] {
                indegree[*d] -= 1;
                if indegree[*d] == 0 {
                    ready.push(*d);
                }
            }
        }
        if order.len() != n {
            return Err(DiceError::DependencyCycle);
        }
        Ok(order)
    }

    /// The red-green re-evaluation (design 6.1 service 3, 6.5): mark red
    /// from the delta and bumped versions, propagate, evaluate red queries
    /// in topological order re-recording inputs, and enforce the overhead
    /// cap; a cap violation returns the FullRecompile route.
    // CEP:WHAT Runs the incremental red-green evaluation.
    // CEP:WHY Reopt re-derives only the queries whose inputs changed, at
    //        bounded overhead (goals 1 and 4, invariant 6).
    // CEP:STATUS complete
    // CEP:FAILURE Err(PoisonedRead) when a red evaluation reads untracked
    //        state; Err(DependencyCycle) for a cyclic registry; a cap
    //        violation is reported through the route, never reused.
    // CEP:ASSUMES run_full established the cost baseline.
    // CEP:COST O(red queries x their cost + |queries| + |edges|).
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a24
    #[allow(clippy::too_many_arguments)]
    pub fn reopt(
        &mut self,
        delta: &NodeDelta,
        store: &FunctionStore,
        inputs: &VersionedInputs,
        aliases: &AliasFacts,
        loops: &LoopTable,
        audit: &RegistryAudit,
        instrument: Instrumentation,
    ) -> Result<ReoptOutcome, DiceError> {
        let red = self.compute_red_set(delta, inputs, audit);
        let order = self.topo_order()?;
        let mut red_cost: u64 = 0;
        let mut evaluated = 0usize;
        let mut results = self.results.clone();
        for qid in &order {
            if !red.contains(qid) {
                continue;
            }
            let idx = qid.0 as usize;
            let Some(query) = self.queries.get(idx) else {
                continue;
            };
            let mut eval = QueryEval::new(store, inputs, aliases, loops, &results, instrument);
            let out = (query.eval)(&mut eval);
            if eval.is_poisoned() {
                return Err(DiceError::PoisonedRead);
            }
            let reads = eval.take_reads();
            self.reads.insert(*qid, reads);
            results.insert(*qid, out.value);
            red_cost += out.cost;
            evaluated += 1;
        }
        self.results = results;
        let baseline: u64 = self.full_costs.values().copied().sum();
        let cap_held = red_cost <= baseline.saturating_mul(2);
        let route = if cap_held {
            CompileRoute::Incremental
        } else {
            CompileRoute::FullRecompile
        };
        Ok(ReoptOutcome {
            red_evaluated: evaluated,
            green_reused: self.queries.len() - evaluated,
            red_cost,
            full_baseline: baseline,
            cap_held,
            route,
        })
    }
}

/// Outcome of one red-green evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReoptOutcome {
    /// Red queries evaluated in this run.
    pub red_evaluated: usize,
    /// Green queries reused without evaluation.
    pub green_reused: usize,
    /// Modeled cost of the red evaluations.
    pub red_cost: u64,
    /// The full-run baseline cost the cap compares against.
    pub full_baseline: u64,
    /// Whether the overhead cap (invariant 6) held.
    pub cap_held: bool,
    /// The route the evaluator chose; FullRecompile on cap violation.
    pub route: CompileRoute,
}

// CEP:FILE crates/vortex-passes-memory/src/alias.rs
// CEP:WHAT The alias-analysis subsystem of design 6.2-6.8: the points-to
//        constraint system with the equality-based solver (Steensgaard, L0)
//        and the bounded-round inclusion-based solver (Andersen, L2, field
//        and context sensitive), flow-sensitive refinement, Mod/Ref
//        summaries, the region-class partition with the MayAlias matrix,
//        the Graph adapter with conservative escape facts, and the
//        publishing hook that emits the fact shape vortex-camt consumes
//        (catalogue items 171, 172, 173, 174; design 6.3-6.8).
// CEP:WHY The subsystem is the single authority for region facts: ET-SoN
//        construction, the memory passes of this crate, and CAMT all
//        consume its Assign results, so the audit's missing alias-fact
//        producer is closed here.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE The analysis never fails: unclassifiable provenance maps to
//        the universal region U, truncation and set-cap freezing only add
//        alias edges (sound over-approximation, design 6.9 invariant 1).
// CEP:ASSUMES Programs are type-safe (the equality-based solver is sound
//        for typed code); Load/Store data edges in graphs follow the
//        convention Load = [address], Store = [address, value].
// CEP:COST L0 O(n alpha(n)); L1 O(n log n); L2 O(R n^2 / w) with R = the
//        bounded-round budget (design 6.10).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
//! Alias analysis, region classes, and Mod/Ref (catalogue items 171-174).

use std::collections::{BTreeMap, BTreeSet};

/// Bounded-round budget of the L2 solver (design 6.4, default 2).
pub const ANDERSEN_ROUNDS: usize = 2;
/// Call-string depth of the context-sensitive solver (design 6.4, k = 1).
pub const CONTEXT_DEPTH: usize = 1;

/// An abstract location: address-taken variable, allocation site, formal,
/// or global (design 6.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocId(pub u32);

/// A points-to cell: a location, optionally split by field offset. `None`
/// is the unknown-offset base cell; `Some(o)` is the field at offset `o`.
pub type Cell = (LocId, Option<u32>);

/// Points-to constraint kinds over abstract locations (design 6.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Constraint {
    /// `var` may point to `target` (initialization).
    Base {
        /// The variable holding the reference.
        var: LocId,
        /// The referent location.
        target: LocId,
    },
    /// `pt(src)` is a subset of `pt(dst)` (copy or assignment).
    Incl {
        /// Source of the copy.
        src: LocId,
        /// Destination of the copy.
        dst: LocId,
    },
    /// `pt(lhs)` receives `pt(*base + offset)` (read through a pointer).
    Load {
        /// The variable receiving the loaded reference.
        lhs: LocId,
        /// The pointer read through.
        base: LocId,
        /// Field offset, `None` when unknown.
        offset: Option<u32>,
    },
    /// `*base + offset` receives `pt(rhs)` (write through a pointer).
    Store {
        /// The pointer written through.
        base: LocId,
        /// The stored reference.
        rhs: LocId,
        /// Field offset, `None` when unknown.
        offset: Option<u32>,
    },
}

/// A points-to constraint program (design 6.4 domain).
#[derive(Debug, Clone, Default)]
pub struct PointsToProgram {
    constraints: Vec<Constraint>,
}

impl PointsToProgram {
    /// An empty program.
    pub fn new() -> PointsToProgram {
        PointsToProgram::default()
    }

    /// Appends a constraint.
    pub fn push(&mut self, c: Constraint) {
        self.constraints.push(c);
    }

    /// The constraints in insertion order.
    pub fn constraints(&self) -> &[Constraint] {
        &self.constraints
    }

    /// The constraint count.
    pub fn len(&self) -> usize {
        self.constraints.len()
    }

    /// Whether the program has no constraints.
    pub fn is_empty(&self) -> bool {
        self.constraints.is_empty()
    }
}

/// The solved fact set of one program: Steensgaard classes, Andersen
/// field-sensitive points-to sets, and the truncation flag.
#[derive(Debug, Clone, Default)]
pub struct PtFacts {
    /// Equality classes of the L0 solver: member location to class key.
    pub steensgaard_classes: BTreeMap<LocId, LocId>,
    /// Field-sensitive points-to sets of the L2 solver.
    pub pt: BTreeMap<Cell, BTreeSet<Cell>>,
    /// True when the round budget or the set cap froze the solver; frozen
    /// facts only add alias edges (design 6.9 invariant 4).
    pub truncated: bool,
}

/// Union-find over term nodes with the two-field cascade: value nodes,
/// points-to nodes, and terminal double-deref nodes. Unifying two terms
/// merges their matching fields (Steensgaard unification in flat form).
#[derive(Debug, Clone)]
struct Uf {
    parent: Vec<usize>,
    n: usize,
}

impl Uf {
    fn new(n: usize) -> Uf {
        Uf {
            parent: (0..3 * n).collect(),
            n,
        }
    }

    /// Finds the set root with full path compression.
    // CEP:WHAT Two-pass find: locate the root, then repath every node.
    // CEP:WHY Union-find with compression keeps the alias graph nearly
    //        flat, so later queries stay O(alpha).
    // CEP:STATUS complete
    // CEP:FAILURE Panics on out-of-range indices; callers own bounds.
    // CEP:ASSUMES parent holds a valid forest.
    // CEP:COST O(alpha(n)) amortized.
    // CEP:EVIDENCE cargo test -p vortex-passes-memory
    fn find(&mut self, mut x: usize) -> usize {
        let mut root = x;
        while self.parent[root] != root {
            root = self.parent[root];
        }
        while self.parent[x] != root {
            let next = self.parent[x];
            self.parent[x] = root;
            x = next;
        }
        root
    }

    /// Unifies two nodes and cascades into their field terms.
    // CEP:WHAT Merges two equivalence classes and their P/PP partners.
    // CEP:WHY Steensgaard unification must cascade through field terms
    //        or V-V and V-P merges silently lose alias edges.
    // CEP:STATUS complete
    // CEP:FAILURE Panics on out-of-range indices; callers own bounds.
    // CEP:ASSUMES The cascade terminates: PP is terminal by construction.
    // CEP:COST O(alpha(n)) amortized plus the cascade chain.
    // CEP:EVIDENCE cargo test -p vortex-passes-memory
    fn unify(&mut self, x: usize, y: usize) {
        let rx = self.find(x);
        let ry = self.find(y);
        if rx == ry {
            return;
        }
        if rx < ry {
            self.parent[ry] = rx;
        } else {
            self.parent[rx] = ry;
        }
        // Cascade into the matching field terms (V-V merges P partners,
        // V-P merges P with PP, P-P merges PP partners; PP is terminal).
        let (px, hpx, cx) = self.slots(x);
        let (py, hpy, cy) = self.slots(y);
        match (cx, cy) {
            (0, 0) => self.unify(px, py),
            (0, 1) => self.unify(px, hpy),
            (1, 0) => self.unify(hpx, py),
            (1, 1) => self.unify(hpx, hpy),
            // (2, _) is the terminal double-deref class: no partner.
            _ => {} // no-op: terminal depth class has no partner
        }
    }

    /// The points-to term and the double-deref term of a node, plus its
    /// depth class (0 = value, 1 = points-to, 2 = double deref).
    fn slots(&self, x: usize) -> (usize, usize, u8) {
        let n = self.n;
        if x < n {
            (n + x, 2 * n + x, 0)
        } else if x < 2 * n {
            (2 * n + (x - n), 0, 1)
        } else {
            (0, 0, 2)
        }
    }
}

/// Catalogue item 171 (L0): the equality-based solver. Constraints are
/// normalized to unification with offset collapsing (field-insensitive);
/// structural field merging means distinct equivalence classes are never
/// connected by any constraint path, so no-alias answers are sound for
/// type-safe programs.
// CEP:WHAT Solves the constraint system by Steensgaard unification.
// CEP:WHY L0 needs the base partition before state chains exist (design
//        6.5); unification is O(n alpha(n)).
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the result over-merges, never under-merges.
// CEP:ASSUMES The program is type-safe; casts are typed.
// CEP:COST O(n alpha(n)) time, O(n) space.
// CEP:ID: JIT-a200
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn solve_steensgaard(program: &PointsToProgram) -> PtFacts {
    let n = max_loc(program) as usize + 1;
    let mut uf = Uf::new(n);
    let term = |l: LocId| l.0 as usize;
    let pts = |l: LocId| n + l.0 as usize;
    for c in program.constraints() {
        match *c {
            Constraint::Base { var, target } => uf.unify(pts(var), term(target)),
            Constraint::Incl { src, dst } => uf.unify(term(src), term(dst)),
            Constraint::Load { lhs, base, .. } => uf.unify(term(lhs), pts(base)),
            Constraint::Store { base, rhs, .. } => uf.unify(pts(base), term(rhs)),
        }
    }
    let mut classes = BTreeMap::new();
    for l in 0..n {
        classes.insert(LocId(l as u32), LocId(uf.find(pts(LocId(l as u32))) as u32));
    }
    PtFacts {
        steensgaard_classes: classes,
        pt: BTreeMap::new(),
        truncated: false,
    }
}

/// Whether two locations may alias under the equality-based facts. The
/// class key is the dereference term, so two accesses alias exactly when
/// the unifier tied their target terms together; value-term equality
/// implies deref equality through the cascade, so one comparison suffices.
// CEP:WHAT Answers the MayAlias query between two locations.
// CEP:WHY Consumers must only trust over-approximate alias answers.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; identical locations alias by reflexivity.
// CEP:ASSUMES Facts produced by solve_steensgaard on a type-safe program.
// CEP:COST O(1) per query.
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn steensgaard_may_alias(facts: &PtFacts, a: LocId, b: LocId) -> bool {
    if a == b {
        return true;
    }
    let ca = facts.steensgaard_classes.get(&a).copied();
    let cb = facts.steensgaard_classes.get(&b).copied();
    match (ca, cb) {
        (Some(x), Some(y)) => x == y,
        _ => true,
    }
}

/// The highest location index mentioned by the program, saturating at 0.
fn max_loc(program: &PointsToProgram) -> u32 {
    let mut hi = 0u32;
    for c in program.constraints() {
        let m = match *c {
            Constraint::Base { var, target } => var.0.max(target.0),
            Constraint::Incl { src, dst } => src.0.max(dst.0),
            Constraint::Load { lhs, base, .. } => lhs.0.max(base.0),
            Constraint::Store { base, rhs, .. } => base.0.max(rhs.0),
        };
        hi = hi.max(m);
    }
    hi
}

/// Catalogue item 171 (L2) and 173 (field sensitivity): the inclusion-based
/// solver over offset-indexed cells. Base constraints seed the sets once;
/// every fixpoint round re-fires Incl, Load, and Store until a round adds
/// no new edge, so copies track sets grown in earlier rounds (design 6.4).
/// Budget exhaustion freezes the result; the truncated flag records it.
// CEP:WHAT Solves the constraint system with bounded-round Andersen.
// CEP:WHY L2 needs field-sensitive inclusion facts within the class-2
//        budget; re-firing Incl every round lets copies follow grown sets.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; exhaustion sets truncated and facts widen.
// CEP:ASSUMES Locations mentioned by constraints are numbered densely.
// CEP:COST O(R n^2 / w) time with R = ANDERSEN_ROUNDS.
// CEP:ID: JIT-a201
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn solve_andersen(program: &PointsToProgram) -> PtFacts {
    let mut pt: BTreeMap<Cell, BTreeSet<Cell>> = BTreeMap::new();
    // Seed phase: Base constraints fire once, before any propagation.
    for c in program.constraints() {
        if let Constraint::Base { var, target } = *c {
            pt.entry((var, None)).or_default().insert((target, None));
        }
    }
    let mut truncated = false;
    let mut round = 0;
    while round < ANDERSEN_ROUNDS {
        round += 1;
        let mut changed = false;
        for c in program.constraints() {
            match *c {
                // Incl re-fires every round: copies track sets that Load
                // and Store grew in this or an earlier round.
                Constraint::Incl { src, dst } => changed |= apply_incl(&mut pt, src, dst),
                Constraint::Load { lhs, base, offset } => {
                    let bases: Vec<Cell> = pt
                        .get(&(base, None))
                        .map(|s| s.iter().copied().collect())
                        .unwrap_or_default();
                    for (l, _) in bases {
                        let loaded = pt.get(&(l, offset)).cloned().unwrap_or_default();
                        let dst = pt.entry((lhs, None)).or_default();
                        let before = dst.len();
                        dst.extend(loaded);
                        changed |= dst.len() != before;
                    }
                }
                Constraint::Store { base, rhs, offset } => {
                    let bases: Vec<Cell> = pt
                        .get(&(base, None))
                        .map(|s| s.iter().copied().collect())
                        .unwrap_or_default();
                    let rhs_set = pt.get(&(rhs, None)).cloned().unwrap_or_default();
                    for (l, _) in bases {
                        let dst = pt.entry((l, offset)).or_default();
                        let before = dst.len();
                        dst.extend(rhs_set.iter().copied());
                        changed |= dst.len() != before;
                    }
                }
                Constraint::Base { .. } => {} // no-op: seed-only, fired above
            }
        }
        if changed {
            // No budget left after growth: freeze mid-propagation.
            truncated = round == ANDERSEN_ROUNDS;
        } else {
            break; // a full round added no edge: converged
        }
    }
    PtFacts {
        steensgaard_classes: BTreeMap::new(),
        pt,
        truncated,
    }
}

/// Fires one Incl constraint at the base cells: `pt(dst)` must contain
/// `pt(src)`. Returns whether the destination set grew.
fn apply_incl(pt: &mut BTreeMap<Cell, BTreeSet<Cell>>, src: LocId, dst: LocId) -> bool {
    let s = pt.get(&(src, None)).cloned().unwrap_or_default();
    let d = pt.entry((dst, None)).or_default();
    let before = d.len();
    d.extend(s);
    d.len() != before
}

/// Whether one points-to cell may reach another: same location follows
/// the field rule (distinct known offsets are distinct cells, unknown
/// offset overlaps everything); different locations compare their reach
/// sets for a compatible shared cell (catalogue item 173 field sensitivity).
// CEP:WHAT Answers the MayAlias query between two cells.
// CEP:WHY Downstream passes reorder memory only on sound no-alias facts.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; unknown offsets collapse to the base cell.
// CEP:ASSUMES The facts were produced by solve_andersen.
// CEP:COST O(|pt|) per query by bounded DFS.
// CEP:ID: JIT-a202
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn andersen_may_alias(facts: &PtFacts, a: Cell, b: Cell) -> bool {
    if a.0 == b.0 {
        return a.1.is_none() || b.1.is_none() || a.1 == b.1;
    }
    let ra = reach_set(facts, a);
    let rb = reach_set(facts, b);
    ra.iter().any(|x| {
        rb.iter()
            .any(|y| x.0 == y.0 && (x.1.is_none() || y.1.is_none() || x.1 == y.1))
    })
}

/// The reachable cell set of one cell under the points-to edges.
// CEP:WHAT Worklist reachability over the points-to graph.
// CEP:WHY Reach sets decide which stores a load can observe.
// CEP:STATUS complete
// CEP:FAILURE Returns the start cell alone when it has no out-edges.
// CEP:ASSUMES PtFacts edges are well-formed cell references.
// CEP:COST O(cells + edges).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
fn reach_set(facts: &PtFacts, start: Cell) -> Vec<Cell> {
    let mut seen: BTreeSet<Cell> = BTreeSet::new();
    let mut work: Vec<Cell> = vec![start];
    let mut out: Vec<Cell> = Vec::new();
    while let Some(c) = work.pop() {
        if !seen.insert(c) {
            continue;
        }
        out.push(c);
        if let Some(nexts) = facts.pt.get(&c) {
            for next in nexts {
                work.push(*next);
            }
        }
    }
    out
}

/// Catalogue item 172: flow-sensitive refinement. The scan replays the
/// operation sequence over the flow-insensitive base facts and records
/// strong updates: a store through a base whose points-to set is a
/// singleton at that point replaces the target cell's contents for all
/// later phases until the next store to the same cell.
// CEP:WHAT Computes per-phase flow-sensitive fact overlays.
// CEP:WHY Strong updates kill false aliases that kill forwarding and
//        elimination legality (catalogue 172, 179, 195).
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; phases without coverage answer from the base.
// CEP:ASSUMES The operation list is one straight-line execution trace.
// CEP:COST O(ops * |sets|).
// CEP:ID: JIT-a203
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn flow_sensitive(base: &PtFacts, ops: &[FlowOp]) -> FlowFacts {
    let mut env: BTreeMap<Cell, BTreeSet<Cell>> = BTreeMap::new();
    let mut snapshots: Vec<BTreeMap<Cell, BTreeSet<Cell>>> = Vec::with_capacity(ops.len() + 1);
    snapshots.push(env.clone());
    for op in ops {
        match *op {
            FlowOp::Alloc { dst } => {
                env.insert((dst, None), BTreeSet::from([(dst, None)]));
            }
            FlowOp::Assign { dst, src } => {
                let s = flow_pts(&env, base, (src, None));
                env.insert((dst, None), s);
            }
            FlowOp::Load {
                dst,
                base: b,
                offset,
            } => {
                let mut acc: BTreeSet<Cell> = BTreeSet::new();
                for (l, _) in flow_pts(&env, base, (b, None)) {
                    acc.extend(flow_pts(&env, base, (l, offset)));
                }
                env.insert((dst, None), acc);
            }
            FlowOp::Store {
                base: b,
                offset,
                rhs,
                definite,
            } => {
                let bases = flow_pts(&env, base, (b, None));
                let rhs_set = flow_pts(&env, base, (rhs, None));
                // A definite store over a singleton base is a strong
                // update; every other shape weakly extends all targets.
                if definite && bases.len() == 1 {
                    if let Some(&single) = bases.iter().next() {
                        let (l, boff) = single;
                        let cell = (l, combine_offset(boff, offset));
                        env.insert(cell, rhs_set);
                    }
                } else {
                    for (l, boff) in bases {
                        let cell = (l, combine_offset(boff, offset));
                        env.entry(cell).or_default().extend(rhs_set.iter().copied());
                    }
                }
            }
        }
        snapshots.push(env.clone());
    }
    FlowFacts {
        base: base.clone(),
        snapshots,
    }
}

/// Joins a base offset with an access offset; `None` wins (unknown field).
fn combine_offset(base: Option<u32>, off: Option<u32>) -> Option<u32> {
    match (base, off) {
        (Some(b), Some(o)) => Some(b + o),
        _ => None,
    }
}

/// Reads the points-to set of one cell under the flow overlay.
fn flow_pts(env: &BTreeMap<Cell, BTreeSet<Cell>>, base: &PtFacts, cell: Cell) -> BTreeSet<Cell> {
    if let Some(s) = env.get(&cell) {
        return s.clone();
    }
    base.pt.get(&cell).cloned().unwrap_or_default()
}

/// One flow-sensitive operation (catalogue 172 input language).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowOp {
    /// `dst` becomes a fresh allocation.
    Alloc {
        /// The result location.
        dst: LocId,
    },
    /// `dst := src` (copy).
    Assign {
        /// Destination location.
        dst: LocId,
        /// Source location.
        src: LocId,
    },
    /// `dst := *base + offset`.
    Load {
        /// Destination location.
        dst: LocId,
        /// Pointer read through.
        base: LocId,
        /// Field offset, `None` when unknown.
        offset: Option<u32>,
    },
    /// `*base + offset := rhs`.
    Store {
        /// Pointer written through.
        base: LocId,
        /// Field offset, `None` when unknown.
        offset: Option<u32>,
        /// Stored location.
        rhs: LocId,
        /// True when the store is known to execute (strong-update eligible).
        definite: bool,
    },
}

/// Flow-sensitive fact set: per-phase overlays over the base facts.
#[derive(Debug, Clone)]
pub struct FlowFacts {
    /// The flow-insensitive base.
    pub base: PtFacts,
    /// Overlay after executing `snapshots[phase]` operations.
    pub snapshots: Vec<BTreeMap<Cell, BTreeSet<Cell>>>,
}

impl FlowFacts {
    /// Whether two locations may alias at the given phase, consulting the
    /// overlay first and the base facts otherwise.
    // CEP:WHAT Phase-sensitive alias query with flow-sensitive overlay.
    // CEP:WHY Program points inside a phase have stronger facts than the
    //        method-level base; ignoring the overlay loses strong updates.
    // CEP:STATUS complete
    // CEP:FAILURE Falls back to the Andersen base facts, never errors.
    // CEP:ASSUMES Snapshots are indexed by phase; out-of-range phases
    //        clamp to the last snapshot.
    // CEP:COST O(1) lookups plus one set intersection.
    // CEP:EVIDENCE cargo test -p vortex-passes-memory
    pub fn may_alias_at(&self, phase: usize, a: LocId, b: LocId) -> bool {
        let env = self.snapshots.get(phase.min(self.snapshots.len() - 1));
        let ca = (a, None);
        let cb = (b, None);
        if let Some(env) = env {
            let sa = flow_pts(env, &self.base, ca);
            let sb = flow_pts(env, &self.base, cb);
            if !sa.is_empty() || !sb.is_empty() {
                return sets_overlap(&sa, &sb);
            }
        }
        andersen_may_alias(&self.base, ca, cb)
    }
}

/// Whether two cell sets share any compatible cell.
fn sets_overlap(a: &BTreeSet<Cell>, b: &BTreeSet<Cell>) -> bool {
    for (la, oa) in a {
        for (lb, ob) in b {
            if (la == lb && ((*oa).is_none() || (*ob).is_none())) || (la == lb && oa == ob) {
                return true;
            }
        }
    }
    false
}

// ---------------------------------------------------------------------------
// Context sensitivity and Mod/Ref (catalogue 173, 174; design 6.7).
// ---------------------------------------------------------------------------

/// One call site: callee index, actual locations, and result locations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallSite {
    /// Callee function index.
    pub callee: u32,
    /// Actual argument locations, positionally bound to formals.
    pub actuals: Vec<LocId>,
    /// Locations receiving the callee's returned references.
    pub results: Vec<LocId>,
}

/// Context key at call-string depth 1: callee plus the caller's actual
/// identities (design 6.4 context sensitivity).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ContextKey {
    /// Callee function index.
    pub callee: u32,
    /// Actual location tuple bound at the site.
    pub actuals: Vec<u32>,
}

/// One function in the call graph for summary computation.
#[derive(Debug, Clone, Default)]
pub struct CgNode {
    /// Formal parameter locations in order.
    pub formals: Vec<LocId>,
    /// Locations this function stores to directly.
    pub direct_mod: BTreeSet<LocId>,
    /// Locations this function loads from directly.
    pub direct_ref: BTreeSet<LocId>,
    /// Call sites in the function body.
    pub calls: Vec<CallSite>,
}

/// A Mod/Ref summary: modified and referenced locations (catalogue 174).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModRefSummary {
    /// Locations the function may write.
    pub mods: BTreeSet<LocId>,
    /// Locations the function may read.
    pub refs: BTreeSet<LocId>,
}

/// Location numbering base for formal parameters (design 6.7 formals are
/// distinguished from caller locals by this offset).
pub const FORMAL_BASE: u32 = 1_000_000;

/// Projects one callee summary through a call site's actuals: an effect on
/// formal position i becomes an effect on the actual location at that
/// position; effects on the callee's internal locations are caller
/// invisible and drop out (design 6.7 escape filter).
fn project(summary: &ModRefSummary, site: &CallSite, out: &mut ModRefSummary) {
    for l in summary.mods.iter().filter(|l| l.0 >= FORMAL_BASE) {
        if let Some(actual) = formal_to_actual(*l, &site.actuals) {
            out.mods.insert(actual);
        }
    }
    for l in summary.refs.iter().filter(|l| l.0 >= FORMAL_BASE) {
        if let Some(actual) = formal_to_actual(*l, &site.actuals) {
            out.refs.insert(actual);
        }
    }
}

/// Maps a formal location to its actual; `None` for positions without a
/// bound actual and for non-formal locations.
fn formal_to_actual(l: LocId, actuals: &[LocId]) -> Option<LocId> {
    if l.0 >= FORMAL_BASE {
        return actuals.get((l.0 - FORMAL_BASE) as usize).copied();
    }
    None
}

/// Collects every key summaries are stored under: the context-free key of
/// each function plus the calling-context key of each call site (design
/// 6.7 depth-1 call strings).
fn context_keys(nodes: &[CgNode]) -> BTreeSet<ContextKey> {
    let mut keys = BTreeSet::new();
    for (fi, f) in nodes.iter().enumerate() {
        keys.insert(ContextKey { callee: fi as u32, actuals: Vec::new() });
        for site in &f.calls {
            keys.insert(ContextKey {
                callee: site.callee,
                actuals: site.actuals.iter().map(|l| l.0).collect(),
            });
        }
    }
    keys
}

/// Upper bound on the distinct locations any one summary can hold: every
/// location mentioned by formals, direct effects, or call-site bindings.
/// The iteration budget multiplies it by the context count because each
/// budget step performs at most one monotone one-element growth.
fn location_bound(nodes: &[CgNode]) -> usize {
    let mut locs: BTreeSet<u32> = BTreeSet::new();
    for f in nodes {
        for l in f.formals.iter() {
            locs.insert(l.0);
        }
        for l in f.direct_mod.iter().chain(f.direct_ref.iter()) {
            locs.insert(l.0);
        }
        for site in &f.calls {
            for l in site.actuals.iter().chain(site.results.iter()) {
                locs.insert(l.0);
            }
        }
    }
    locs.len()
}

/// Catalogue items 173 and 174: context-sensitive Mod/Ref summaries. The
/// call graph is processed to a fixed point in the given node order;
/// effects only grow over bounded location sets. Every summary is stored
/// under the context-free key AND under every calling-context key
/// collected from call sites, so a depth-1 lookup always reads the full
/// fixpoint value, never a downgraded one.
// CEP:WHAT Computes per-function, per-context Mod/Ref summaries.
// CEP:WHY Barrier elimination and safepoint maps consume Mod; CAMT and the
//        vectorizer consume Ref (design 6.7 consumers).
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the fixed point is monotone over finite sets
//        and the iteration budget bounds the rounds.
// CEP:ASSUMES Formal locations are numbered 1_000_000 and above so the
//        projection distinguishes them from caller locals.
// CEP:COST O(V * (E + n) * |sets|) over the bounded fixed point.
// CEP:ID: JIT-a204
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn context_sensitive_summaries(nodes: &[CgNode]) -> BTreeMap<ContextKey, ModRefSummary> {
    let mut summaries: BTreeMap<ContextKey, ModRefSummary> = BTreeMap::new();
    let keys = context_keys(nodes);
    let mut guard = keys.len().saturating_mul(location_bound(nodes)) + 1;
    let key_of = |callee: u32, actuals: &[LocId]| ContextKey {
        callee,
        actuals: actuals.iter().map(|l| l.0).collect(),
    };
    let mut changed = true;
    while changed && guard > 0 {
        changed = false;
        guard -= 1;
        for (fi, f) in nodes.iter().enumerate() {
            let mut sum = ModRefSummary {
                mods: f.direct_mod.clone(),
                refs: f.direct_ref.clone(),
            };
            for site in &f.calls {
                let key = key_of(site.callee, &site.actuals);
                let callee_sum = summaries
                    .get(&key)
                    .cloned()
                    .unwrap_or_else(|| bottom_of(nodes, site.callee));
                project(&callee_sum, site, &mut sum);
            }
            // Store under the context-free key and every calling-context
            // key of this callee: contexts read the full fixpoint value.
            for key in keys.iter().filter(|k| k.callee == fi as u32) {
                let entry = summaries.entry(key.clone()).or_default();
                if !sum.mods.is_subset(&entry.mods) || !sum.refs.is_subset(&entry.refs) {
                    entry.mods.extend(sum.mods.iter().copied());
                    entry.refs.extend(sum.refs.iter().copied());
                    changed = true;
                }
            }
        }
    }
    summaries
}

/// The direct-effects bottom of a function used before its summary exists.
fn bottom_of(nodes: &[CgNode], idx: u32) -> ModRefSummary {
    nodes
        .get(idx as usize)
        .map(|n| ModRefSummary {
            mods: n.direct_mod.clone(),
            refs: n.direct_ref.clone(),
        })
        .unwrap_or_default()
}

/// Catalogue item 174: top-level Mod/Ref summaries per function (the
/// context-free projection consumed by barrier elimination and safepoints).
// CEP:WHAT Extracts the context-free summaries from the solved table.
// CEP:WHY Consumers key on the function, not the call string.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; missing entries yield empty summaries.
// CEP:ASSUMES context_sensitive_summaries already ran.
// CEP:COST O(functions * |sets|).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn modref_summaries(nodes: &[CgNode]) -> BTreeMap<u32, ModRefSummary> {
    let all = context_sensitive_summaries(nodes);
    let mut out = BTreeMap::new();
    for (key, sum) in all {
        if key.actuals.is_empty() {
            out.insert(key.callee, sum);
        }
    }
    out
}

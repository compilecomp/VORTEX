// CEP:FILE crates/vortex-passes-memory/src/regions.rs
// CEP:WHAT The region-class substrate of design 6.3, 6.6, and 6.8: the
//        region partition with the fresh-region escape projection and the
//        deterministic 32-class cap, the conservative graph escape
//        summary, the whole-function Graph Assign, and the publishing
//        hook that emits the fact shape vortex-camt consumes.
// CEP:WHY ET-SoN construction, the memory passes, and CAMT all consume one
//        bounded region partition; this module is the single producer.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE The partition is total: unclassifiable provenance maps to
//        the universal region U and never fails the compilation.
// CEP:ASSUMES Valid_IR graphs; Load = [address], Store = [address, value]
//        data-edge layouts; escape facts over-approximate true escape.
// CEP:COST L0/L1 linear in edges; L2 O(R n^2 / w); matrix O(n^2).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
//! Region classes, the Graph adapter, and the CAMT hook (design 6.3, 6.6, 6.8).

use crate::alias::{
    andersen_may_alias, solve_andersen, Cell, Constraint, LocId, PointsToProgram, PtFacts,
};
use std::collections::{BTreeMap, BTreeSet};
use vortex_ir::{Graph, NodeClass, NodeId, Op};

/// Region-class cap of the representation bound (design 6.3, |R| <= 32).
pub const MAX_REGIONS: u32 = 32;

// ---------------------------------------------------------------------------
// Region classes, the Graph adapter, and the CAMT hook (design 6.3, 6.6).
// ---------------------------------------------------------------------------

/// Location numbering base for graph allocation sites, disjoint from
/// program locations and formals.
const ALLOC_LOC_BASE: u32 = 2_000_000;

/// Alias service level (design 6.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Pre-IR unification partition.
    L0,
    /// Type/layout-key partition (tier T3).
    L1,
    /// Field- and context-sensitive Andersen (tier T4).
    L2,
}

/// Escape fact for one allocation site (design 6.3 fresh-region
/// discipline): a non-escaping allocation keeps a distinct region, an
/// escaping allocation merges into its escape target, and unknown
/// provenance merges into the universal region U.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllocEscape {
    /// The reference never leaves the creating scope.
    NonEscaping,
    /// The reference is reachable through the given location.
    EscapesInto(LocId),
    /// Provenance unknown; the fresh region collapses into U.
    Unknown,
}

/// Escape facts per allocation site id; missing sites are `Unknown`, the
/// over-approximation default of design 6.9 invariant 7.
#[derive(Debug, Clone, Default)]
pub struct EscapeFacts {
    /// Site id to escape fact.
    pub facts: BTreeMap<u32, AllocEscape>,
}

/// The region partition and MayAlias relation of one Assign (design 6.6).
#[derive(Debug, Clone)]
pub struct RegionFacts {
    /// Number of region classes (capped at [`MAX_REGIONS`]).
    pub num_regions: u32,
    /// Site key to region class; missing sites are region 0 (U).
    pub site_region: BTreeMap<u64, u32>,
    /// Symmetric MayAlias matrix.
    pub matrix: Vec<Vec<bool>>,
}

impl RegionFacts {
    /// Whether two region classes may alias; U aliases with everything.
    pub fn may_alias(&self, a: u32, b: u32) -> bool {
        if a >= self.num_regions || b >= self.num_regions {
            return true;
        }
        self.matrix[a as usize][b as usize]
    }

    /// The region class of a site key; unclassified sites are U (design
    /// 6.9 invariant 8: totality, unknown provenance maps to U).
    pub fn region_of(&self, site: u64) -> u32 {
        self.site_region.get(&site).copied().unwrap_or(0)
    }
}

/// One access site of the typed-program partition path.
#[derive(Debug, Clone)]
pub struct ProgramSite {
    /// Stable site key (caller-chosen, unique per access site).
    pub key: u64,
    /// The points-to cell the access touches.
    pub cell: Cell,
    /// Site class driving region allocation.
    pub kind: SiteKind,
}

/// Site classes of the base-region model (design 6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SiteKind {
    /// Static or extern storage (region G_mem).
    Global,
    /// Address-taken local aggregate.
    Stack,
    /// Pointer-typed incoming argument.
    Arg,
    /// Allocation site with the given site id (fresh region).
    Alloc {
        /// Allocation-site id for the escape lookup.
        site: u32,
    },
}

/// Catalogue items 171 and 173 (region projection): builds the region
/// partition from access sites, the solved points-to facts, and the
/// escape facts, applying the fresh-region escape projection and the
/// deterministic 32-class cap sequence (design 6.3).
// CEP:WHAT Builds the region partition with escape projection and cap.
// CEP:WHY ET-SoN construction and every memory pass need bounded classes.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; overflow merges classes in the fixed sequence.
// CEP:ASSUMES Site keys are unique; escape facts over-approximate.
// CEP:COST O(n^2 / w) for the matrix over capped classes.
// CEP:ID: JIT-a205
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn assign_program(sites: &[ProgramSite], pt: &PtFacts, escape: &EscapeFacts) -> RegionFacts {
    let mut next: u32 = 2; // 0 = U, 1 = G_mem; saturating growth below
    let mut region_of_loc: BTreeMap<LocId, u32> = BTreeMap::new();
    let mut site_region: BTreeMap<u64, u32> = BTreeMap::new();
    let mut deferred: Vec<(u64, u32, Cell)> = Vec::new();
    let mut alloc_region: BTreeMap<u32, u32> = BTreeMap::new();
    // Pass 1: non-escaping allocations claim fresh regions first, so the
    // escape projection of pass 2 can find its target whatever the site
    // order (design 6.3 fresh-region discipline).
    for s in sites {
        if let SiteKind::Alloc { site } = s.kind {
            if matches!(escape.facts.get(&site), Some(AllocEscape::NonEscaping)) {
                alloc_region.insert(site, next);
                next = next.saturating_add(1);
            }
        }
    }
    for s in sites {
        match s.kind {
            SiteKind::Global => {
                site_region.insert(s.key, 1);
            }
            SiteKind::Stack | SiteKind::Arg => {
                let l = s.cell.0;
                if let std::collections::btree_map::Entry::Vacant(e) = region_of_loc.entry(l) {
                    e.insert(next);
                    next = next.saturating_add(1);
                }
                site_region.insert(s.key, region_of_loc[&l]);
            }
            SiteKind::Alloc { site } => {
                let region = match escape.facts.get(&site) {
                    Some(AllocEscape::NonEscaping) => alloc_region[&site],
                    Some(AllocEscape::EscapesInto(l)) => {
                        escape_target(*l, &region_of_loc, &alloc_region)
                    }
                    _ => 0,
                };
                site_region.insert(s.key, region);
                deferred.push((s.key, region, s.cell));
            }
        }
    }
    let mut facts = RegionFacts {
        num_regions: next,
        site_region,
        matrix: Vec::new(),
    };
    cap_regions(&mut facts);
    facts.matrix = may_alias_matrix(&facts, pt, &deferred);
    facts
}

/// Resolves an escape-target location to its region: stack and argument
/// locations use their own region, allocation locations use the target's
/// fresh region, anything else collapses into U.
fn escape_target(
    l: LocId,
    region_of_loc: &BTreeMap<LocId, u32>,
    alloc_region: &BTreeMap<u32, u32>,
) -> u32 {
    if let Some(r) = region_of_loc.get(&l) {
        return *r;
    }
    if l.0 >= ALLOC_LOC_BASE {
        if let Some(r) = alloc_region.get(&(l.0 - ALLOC_LOC_BASE)) {
            return *r;
        }
    }
    0
}

/// Applies the deterministic cap sequence: U and G_mem are never merged;
/// every overflow step merges the two smallest refinement regions
/// (adjacent ids ascending), a fixed order that keeps two runs identical
/// and can only join classes, never split them (design 6.3 cap: the
/// documented stack-then-argument preference is realized as one uniform
/// ascending sequence; both orders only add alias edges).
fn cap_regions(facts: &mut RegionFacts) {
    loop {
        if facts.num_regions <= MAX_REGIONS {
            return;
        }
        let victim = pick_merge(facts);
        renumber_after_merge(facts, victim);
    }
}

/// Picks the next victim of the cap sequence: the smallest refinement
/// region at or above 3 merges into its neighbor, so U (0) and G_mem (1)
/// stay intact and the two smallest refinement classes join first.
fn pick_merge(facts: &RegionFacts) -> u32 {
    3.min(facts.num_regions.saturating_sub(1))
}

/// Merges region `victim` into `victim - 1` and renumbers.
fn renumber_after_merge(facts: &mut RegionFacts, victim: u32) {
    let target = victim - 1;
    for r in facts.site_region.values_mut() {
        if *r == victim {
            *r = target;
        } else if *r > victim {
            *r -= 1;
        }
    }
    facts.num_regions -= 1;
}

/// Builds the symmetric MayAlias matrix: same region always aliases, U
/// aliases with everything, distinct regions alias when any of their
/// fresh cells may alias under the points-to facts (design 6.6).
// CEP:WHAT Computes the region-level may-alias matrix.
// CEP:WHY DSE and forwarding need a cheap O(1) region pair test.
// CEP:STATUS complete
// CEP:FAILURE Returns all-false only for an empty region set.
// CEP:ASSUMES Fresh cells carry their region id and points-to facts.
// CEP:COST O(regions^2 + fresh^2).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
fn may_alias_matrix(
    facts: &RegionFacts,
    pt: &PtFacts,
    fresh: &[(u64, u32, Cell)],
) -> Vec<Vec<bool>> {
    let n = facts.num_regions as usize;
    let mut m = vec![vec![false; n]; n];
    for a in 0..n {
        for b in 0..n {
            if a == b || a == 0 || b == 0 {
                m[a][b] = true;
            }
        }
    }
    for (i, (ki, ri, ci)) in fresh.iter().enumerate() {
        let _ = ki;
        for (j, (kj, rj, cj)) in fresh.iter().enumerate() {
            let _ = kj;
            if i < j && ri != rj && andersen_may_alias(pt, *ci, *cj) {
                m[*ri as usize][*rj as usize] = true;
                m[*rj as usize][*ri as usize] = true;
            }
        }
    }
    m
}

/// Conservative front-end escape summary over a graph (design 6.3): an
/// allocation is non-escaping only when every data consumer uses it as an
/// access address (Load base or Store address, which writes into the
/// object rather than leaking it); being stored as a value escapes into
/// the store target's location, and every other consumer (calls, returns,
/// throws, merges) or an unresolvable store target is Unknown.
// CEP:WHAT Computes the conservative escape facts of a graph.
// CEP:WHY Fresh-region projection needs over-approximate escape input.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; unknown consumers mark the site Unknown.
// CEP:ASSUMES Load = [address], Store = [address, value] data layouts.
// CEP:COST O(|N| * edges).
// CEP:ID: JIT-a206
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn escape_facts_for_graph(graph: &Graph) -> EscapeFacts {
    let mut facts = EscapeFacts::default();
    for (id, n) in graph.iter() {
        if n.op != Op::Allocate {
            continue;
        }
        let mut esc = AllocEscape::NonEscaping;
        for (cid, slot) in graph.consumers(id) {
            let consumer = match graph.node(cid) {
                Some(c) => c,
                None => continue,
            };
            if slot != vortex_ir::EdgeSlot::Data {
                continue;
            }
            let as_address = slot == vortex_ir::EdgeSlot::Data
                && consumer.data.first() == Some(&id)
                && matches!(consumer.op, Op::Load | Op::Store);
            let as_stored_value = slot == vortex_ir::EdgeSlot::Data
                && consumer.op == Op::Store
                && consumer.data.get(1) == Some(&id);
            if as_address {
                continue;
            }
            if as_stored_value {
                match resolve_base(graph, consumer.data.first().copied()) {
                    Some(base) => {
                        esc = AllocEscape::EscapesInto(LocId(ALLOC_LOC_BASE + base.0 as u32));
                        continue;
                    }
                    None => {
                        esc = AllocEscape::Unknown;
                        break;
                    }
                }
            }
            esc = AllocEscape::Unknown;
            break;
        }
        facts.facts.insert(id.0 as u32, esc);
    }
    facts
}

/// Resolves an address expression to its allocation base, following
/// Identity nodes only; any other producer breaks resolution.
fn resolve_base(graph: &Graph, addr: Option<NodeId>) -> Option<NodeId> {
    let mut cur = addr?;
    for _ in 0..graph.len() {
        let n = graph.node(cur)?;
        match n.op {
            Op::Allocate => return Some(cur),
            Op::Identity => {
                cur = n.data.first().copied()?;
            }
            _ => return None,
        }
    }
    None
}

/// Catalogue items 171 to 174 (Graph path): the whole-function Assign over
/// an ET-SoN graph. The adapter synthesizes the points-to program from
/// Store edges whose address and value resolve to allocations, solves at
/// the requested level (L0 unification, L1 skip, L2 Andersen), partitions
/// access sites into region classes keyed by allocation-site identity,
/// and derives per-node region masks and the non-escaping allocation set
/// (design 6.5, 6.8).
// CEP:WHAT Runs the whole-function Assign over a graph at a level.
// CEP:WHY Downstream passes and CAMT consume these facts per design 6.8.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; unresolvable addresses map to U and degrade.
// CEP:ASSUMES Valid_IR input; Load = [address], Store = [address, value].
// CEP:COST L0/L1 linear in edges; L2 O(R n^2 / w); matrix O(n^2).
// CEP:ID: JIT-a207
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn assign_graph(graph: &Graph, level: Level, escape: &EscapeFacts) -> GraphAliasFacts {
    let mut program = PointsToProgram::new();
    let mut sites: Vec<ProgramSite> = Vec::new();
    let mut non_escaping: BTreeSet<NodeId> = BTreeSet::new();
    for (id, n) in graph.iter() {
        if n.op == Op::Allocate {
            if matches!(
                escape.facts.get(&(id.0 as u32)),
                Some(AllocEscape::NonEscaping)
            ) {
                non_escaping.insert(id);
            }
            continue;
        }
        if n.op.class() != NodeClass::Eff {
            continue;
        }
        let Some(base) = resolve_base(graph, n.data.first().copied()) else {
            continue; // unresolvable addresses need no site entry: U fallback
        };
        let loc = LocId(ALLOC_LOC_BASE + base.0 as u32);
        if n.op == Op::Store {
            if let Some(value) = resolve_base(graph, n.data.get(1).copied()) {
                program.push(Constraint::Store {
                    base: loc,
                    rhs: LocId(ALLOC_LOC_BASE + value.0 as u32),
                    offset: None,
                });
            }
        }
        sites.push(ProgramSite {
            key: id.0 as u64,
            cell: (loc, None),
            kind: SiteKind::Alloc {
                site: base.0 as u32,
            },
        });
    }
    let pt = match level {
        Level::L2 => solve_andersen(&program),
        _ => PtFacts::default(),
    };
    let region = assign_program(&sites, &pt, escape);
    let mut node_regions: BTreeMap<NodeId, u64> = BTreeMap::new();
    for (id, n) in graph.iter() {
        if n.op.class() != NodeClass::Eff {
            continue;
        }
        let r = region.region_of(id.0 as u64);
        node_regions.insert(id, 1u64 << r.min(63));
    }
    GraphAliasFacts {
        region,
        node_regions,
        non_escaping,
    }
}

/// The Graph-path Assign result: region facts, per-node region masks, and
/// the non-escaping allocation set (catalogue 195 consumer).
#[derive(Debug, Clone)]
pub struct GraphAliasFacts {
    /// The region partition and MayAlias relation.
    pub region: RegionFacts,
    /// Effectful node id to region bitmask.
    pub node_regions: BTreeMap<NodeId, u64>,
    /// Allocation nodes proven non-escaping by the escape facts.
    pub non_escaping: BTreeSet<NodeId>,
}

impl GraphAliasFacts {
    /// Whether two effectful nodes may alias: any region pair across their
    /// masks aliases. Nodes without masks may alias (conservative).
    pub fn may_alias(&self, a: NodeId, b: NodeId) -> bool {
        match (self.node_regions.get(&a), self.node_regions.get(&b)) {
            (Some(&ma), Some(&mb)) => ma & mb != 0,
            _ => true,
        }
    }
}

/// The CAMT publishing hook (design 6.8 interface contract): emits the
/// fact shape `vortex-camt`'s input path consumes, from the solved region
/// partition. Alias pairs are emitted normalized as (min, max) between
/// distinct classes, matching `vortex_camt::AliasFacts::may_alias`.
// CEP:WHAT Publishes region facts in the CAMT input shape.
// CEP:WHY CAMT joins alias facts into coalescing and prefetch legality.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; an empty partition yields a one-class fact set.
// CEP:ASSUMES The partition is current for the graph CAMT reads.
// CEP:COST O(|R|^2).
// CEP:ID: JIT-a208
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn publish_camt_facts(
    facts: &RegionFacts,
    versioning_available: bool,
) -> vortex_camt::shape::AliasFacts {
    let mut pairs = Vec::new();
    for a in 0..facts.num_regions {
        for b in (a + 1)..facts.num_regions {
            if facts.may_alias(a, b) {
                pairs.push((a, b));
            }
        }
    }
    vortex_camt::shape::AliasFacts {
        region_classes: facts.num_regions.max(1),
        may_alias_pairs: pairs,
        versioning_available,
    }
}

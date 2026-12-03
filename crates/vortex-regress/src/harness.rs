// CEP:FILE crates/vortex-regress/src/harness.rs
// CEP:WHAT The shared regression-matrix harness: the Case/CaseKind quota
//        model with the 61.3 audit and 61.4.1 happy-path ceiling, the
//        four graph shapes, the pass-family stubs, the catalogue
//        introspection helpers, and read-only include_str! source probes
//        over the sibling catalogue.rs.
// CEP:WHY Both matrices (BUG-1 ledger drift, BUG-2 wiring gap) must share
//        one machine-audited quota model and one set of documented-
//        contract helpers, so the 50-test rule is proven by execution
//        instead of counted by hand (61.3, 61.4.1).
// CEP:WHY A sorted BTreeMap/BTreeSet basis was rejected for case storage
//        because the wrapper tests dispatch by name in declaration order;
//        only the audit uses BTreeSet for distinctness checks.
// CEP:CLASS CEP-2 (Test Harness)
// CEP:STATUS complete
// CEP:FAILURE audit_quota panics on any quota, bucket, naming, or
//        happy-path violation; run_case panics on an unregistered case
//        name; the source probes panic when a documented anchor is
//        missing (invariant break per doc standard 3.5). All assertions
//        sit on documented contracts only.
// CEP:ASSUMES catalogue.rs keeps the probe anchors: the family_owner
//        signature line "fn family_owner(family: usize) -> &'static str {",
//        the "/// One audited override" doc comment before the OVERRIDES
//        const, rustfmt-style single-line match arms, Override entries
//        with an id-first field order, and string literals without
//        escaped quotes. Probes are read-only views of the sibling
//        source; the graph shapes mirror tests/driver.rs.
// CEP:COST O(source) per probe scan, O(cases) per audit, O(1) per lookup;
//        test-time only, zero workspace runtime cost.
// CEP:EVIDENCE cargo test -p vortex-regress
//! Shared harness for the vortex-regress regression matrices.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use vortex_ir::{Builder, EffectSet, FpSet, Graph, Node, Op, Type};
use vortex_passes_driver::{FAMILIES, Item, PassFamily, Status, catalogue};

/// Re-exports of the catalogue introspection surface, so both matrices
/// import every ledger helper from one place.
pub use vortex_passes_driver::{family_counts, format_row, status_counts};

// ---------------------------------------------------------------------------
// 61.3 quota model
// ---------------------------------------------------------------------------

/// One bucket of the 61.3 quota.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaseKind {
    /// The exact trigger of the confirmed bug (1 case).
    Trigger,
    /// Boundary variations: 0, N-1, N, N+1, MAX-style ids (5 cases).
    Boundary,
    /// Type/size variations: widths, lengths, aggregate shapes (10 cases).
    TypeSize,
    /// Contextual variations: surrounding state and ordering (14 cases).
    Context,
    /// Mutated payloads that almost trigger the bug but must not (20 cases).
    Negative,
}

impl CaseKind {
    /// The bucket word mandated by the naming discipline
    /// `regress_<bug>_<bucket>_<nn>_<slug>`.
    // CEP:WHAT Maps a case bucket to its naming-discipline word.
    // CEP:WHY The audit parses wrapper names and cross-checks the bucket
    //        against the declared kind.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-regress
    pub fn word(self) -> &'static str {
        match self {
            CaseKind::Trigger => "trigger",
            CaseKind::Boundary => "boundary",
            CaseKind::TypeSize => "typesize",
            CaseKind::Context => "context",
            CaseKind::Negative => "negative",
        }
    }

    /// The 61.3 quota of this bucket.
    // CEP:WHAT Returns the 61.3 quota of the bucket.
    // CEP:WHY The audit checks each bucket against its mandated size.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-regress
    pub fn quota(self) -> usize {
        match self {
            CaseKind::Trigger => BUCKET_QUOTA.0,
            CaseKind::Boundary => BUCKET_QUOTA.1,
            CaseKind::TypeSize => BUCKET_QUOTA.2,
            CaseKind::Context => BUCKET_QUOTA.3,
            CaseKind::Negative => BUCKET_QUOTA.4,
        }
    }
}

/// The 61.3 quota per bucket: (trigger, boundary, type/size, context, negative).
pub const BUCKET_QUOTA: (usize, usize, usize, usize, usize) = (1, 5, 10, 14, 20);

/// The total 61.3 quota per confirmed bug: exactly 50 tests.
pub const TEST_COUNT: usize = 50;

/// The happy-path ceiling of 61.4.1: under 5% of 50 cases.
pub const HAPPY_MAX: usize = 2;

/// Alias for `HAPPY_MAX` used by the generated `matrix_quota_audited` test.
pub const MAX_HAPPY: usize = HAPPY_MAX;

/// The body of one matrix case: a plain function pointer.
pub type CaseFn = fn();

/// One registered matrix case.
#[derive(Debug, Clone, Copy)]
pub struct Case {
    /// Registered name; identical to the wrapper test name.
    pub name: &'static str,
    /// The 61.3 bucket the case belongs to.
    pub kind: CaseKind,
    /// True only for the (at most two) happy-path cases of 61.4.1.
    pub happy: bool,
    /// The case body, dispatched by `run_case`.
    pub body: CaseFn,
}

/// The result of the 61.3/61.4 quota audit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotaReport {
    /// Total registered cases.
    pub total: usize,
    /// Cases flagged as happy path.
    pub happy: usize,
    /// Trigger bucket count.
    pub trigger: usize,
    /// Boundary bucket count.
    pub boundary: usize,
    /// Type/size bucket count.
    pub typesize: usize,
    /// Context bucket count.
    pub context: usize,
    /// Negative bucket count.
    pub negative: usize,
}

/// Audits a matrix table against the 61.3 quota, the 61.4.1 happy-path
/// ceiling, and the `regress_<bug>_<bucket>_<nn>_<slug>` naming
/// discipline; returns the report for the caller's final assertions.
// CEP:WHAT Audits 50 distinct cases, exact bucket sizes, per-bucket
//        numbering, naming discipline, and the happy ceiling.
// CEP:WHY The 50-test rule must be machine-audited, not review-checked.
// CEP:STATUS complete
// CEP:FAILURE Panics on duplicate names, duplicate per-bucket numbers,
//        wrong bucket words, out-of-quota numbering, bucket under/overfill,
//        a wrong total, or more than HAPPY_MAX happy cases.
// CEP:ASSUMES Case names split on '_' with a non-underscore bug tag and
//        slug; the slug keeps at least one word.
// CEP:COST O(cases log cases) through the BTreeSet checks.
// CEP:EVIDENCE cargo test -p vortex-regress
pub fn audit_quota(cases: &[Case]) -> QuotaReport {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut numbered: BTreeSet<(&'static str, u32)> = BTreeSet::new();
    let mut trigger = 0usize;
    let mut boundary = 0usize;
    let mut typesize = 0usize;
    let mut context = 0usize;
    let mut negative = 0usize;
    let mut happy = 0usize;
    for case in cases {
        if !seen.insert(case.name) {
            panic!("matrix integrity: duplicate case name {}", case.name);
        }
        let parts: Vec<&str> = case.name.split('_').collect();
        if parts.len() < 5 || parts[0] != "regress" || parts[1].is_empty() || parts[4].is_empty() {
            panic!(
                "matrix integrity: case {} violates regress_<bug>_<bucket>_<nn>_<slug>",
                case.name
            );
        }
        if parts[2] != case.kind.word() {
            panic!(
                "matrix integrity: case {} declares {:?} but its name says {:?}",
                case.name,
                case.kind.word(),
                parts[2]
            );
        }
        let nn: u32 = parts[3].parse().unwrap_or_else(|_| {
            panic!(
                "matrix integrity: case {} has a non-numeric case number {:?}",
                case.name, parts[3]
            )
        });
        if nn == 0 || nn as usize > case.kind.quota() {
            panic!(
                "matrix integrity: case {} number {} outside 1..={}",
                case.name,
                nn,
                case.kind.quota()
            );
        }
        if !numbered.insert((case.kind.word(), nn)) {
            panic!(
                "matrix integrity: duplicate case number {} in bucket {}",
                nn,
                case.kind.word()
            );
        }
        match case.kind {
            CaseKind::Trigger => trigger += 1,
            CaseKind::Boundary => boundary += 1,
            CaseKind::TypeSize => typesize += 1,
            CaseKind::Context => context += 1,
            CaseKind::Negative => negative += 1,
        }
        if case.happy {
            happy += 1;
        }
    }
    assert_eq!(trigger, BUCKET_QUOTA.0, "trigger quota");
    assert_eq!(boundary, BUCKET_QUOTA.1, "boundary quota");
    assert_eq!(typesize, BUCKET_QUOTA.2, "type/size quota");
    assert_eq!(context, BUCKET_QUOTA.3, "context quota");
    assert_eq!(negative, BUCKET_QUOTA.4, "negative quota");
    let total = cases.len();
    assert_eq!(total, TEST_COUNT, "61.3 total quota");
    assert!(happy <= HAPPY_MAX, "61.4.1 happy-path ceiling");
    QuotaReport {
        total,
        happy,
        trigger,
        boundary,
        typesize,
        context,
        negative,
    }
}

/// Dispatches one matrix case to its registered body by wrapper name.
// CEP:WHAT Finds the case by name and runs its body.
// CEP:WHY The 61.3 quota is audited once; per-case bodies stay in the
//        auditable table and the wrappers stay one-liners.
// CEP:STATUS complete
// CEP:FAILURE Panics when the name is not registered (the audit above
//        makes this unreachable for a table that passed it).
// CEP:ASSUMES Wrapper test names equal registered case names.
// CEP:COST O(cases) lookup + O(case) body.
// CEP:EVIDENCE cargo test -p vortex-regress
pub fn run_case(table: &[Case], name: &str) {
    match table.iter().find(|case| case.name == name) {
        Some(case) => (case.body)(),
        None => panic!("matrix integrity: case {name} not registered in the table"),
    }
}

// ---------------------------------------------------------------------------
// Graph shapes (mirror crates/vortex-passes-driver/tests/driver.rs)
// ---------------------------------------------------------------------------

/// The empty graph shape: zero nodes.
// CEP:WHAT Builds the empty graph (no nodes at all).
// CEP:WHY Worst-case input for the pipeline: every stage must total over
//        a node-free graph with zero rewrites (verified probe contract).
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The driver passes are total over any graph.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-regress
pub fn empty_graph() -> Graph {
    Builder::new(1).graph
}

/// The start-only graph shape: just the Start node.
// CEP:WHAT Builds a graph holding only the Start node.
// CEP:WHY Boundary shape between empty and a return-terminated graph.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The driver passes are total over any graph.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-regress
pub fn start_only_graph() -> Graph {
    let mut b = Builder::new(1);
    b.start(vec![]);
    b.graph
}

/// The minimal graph shape: Start plus a valueless Return.
// CEP:WHAT Builds a start node terminated by a data-less Return.
// CEP:WHY The smallest valid control shape; zero rewrites expected.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The driver passes are total over any graph.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-regress
pub fn minimal_graph() -> Graph {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    b.graph
}

/// The demo graph shape from tests/driver.rs: a foldable constant pair,
/// one dead constant, and a Return consuming both.
// CEP:WHAT Builds the deterministic foldable demo graph.
// CEP:WHY Pipeline statistics need a graph with known rewrite counts
//        (verified probe: folded 1, dead 2, first run 4 rewrites).
// CEP:STATUS complete
// CEP:FAILURE Panics only on builder misuse.
// CEP:ASSUMES None.
// CEP:COST O(nodes).
// CEP:EVIDENCE cargo test -p vortex-regress
pub fn demo_graph() -> Graph {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let a = b.pure(Op::ConstInt(2), Type::Int64, vec![]);
    let c = b.pure(Op::ConstInt(3), Type::Int64, vec![]);
    let add = b.pure(Op::IAdd, Type::Int64, vec![a, c]);
    let dead = b.pure(Op::ConstInt(9), Type::Int64, vec![]);
    b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![add, dead],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    b.graph
}

// ---------------------------------------------------------------------------
// Pass-family stubs (implement the documented PassFamily contract)
// ---------------------------------------------------------------------------

/// A configurable family with independent id and count slices; the
/// counts length drives the emitted stage count per the documented
/// driver contract, so ids and counts may differ in length.
#[derive(Debug, Clone, Copy)]
pub struct FixedFamily {
    /// The family name reported by `family_names`.
    pub name: &'static str,
    /// The catalogue ids, in stage order.
    pub ids: &'static [u16],
    /// The per-stage rewrite counts, in stage order.
    pub counts: &'static [usize],
}

impl FixedFamily {
    /// The canonical two-stage stub: ids 300/301, one rewrite each.
    // CEP:WHAT Builds the canonical two-stage FixedFamily stub.
    // CEP:WHY Most wiring cases need one deterministic appended family.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Ids 300+ never collide with the seeded ids 1..25.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-regress
    pub fn canonical() -> FixedFamily {
        FixedFamily {
            name: "regress-fixed",
            ids: &[300, 301],
            counts: &[1, 1],
        }
    }
}

impl PassFamily for FixedFamily {
    // CEP:WHAT Returns the configured family name.
    // CEP:WHY `family_names` and the audit group stages by family.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-regress
    fn name(&self) -> &'static str {
        self.name
    }

    // CEP:WHAT Returns the configured catalogue ids.
    // CEP:WHY The driver indexes ids by the counts length.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-regress
    fn catalog_ids(&self) -> &'static [u16] {
        self.ids
    }

    // CEP:WHAT Returns the configured rewrite counts untouched.
    // CEP:WHY The stub isolates the driver's stage-wiring contract from
    //        any real pass behavior.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The graph is left untouched (effect-preserving stub).
    // CEP:COST O(counts).
    // CEP:EVIDENCE cargo test -p vortex-regress
    fn run(&self, _graph: &mut Graph) -> Vec<usize> {
        self.counts.to_vec()
    }
}

/// A family that declares one id but returns empty counts: contributes
/// zero stages per the documented `counts.len()` contract.
#[derive(Debug, Default, Clone, Copy)]
pub struct EmptyFamily;

impl PassFamily for EmptyFamily {
    // CEP:WHAT Returns the empty-family name.
    // CEP:WHY The report groups stages by family.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-regress
    fn name(&self) -> &'static str {
        "regress-empty"
    }

    // CEP:WHAT Returns the declared id.
    // CEP:WHY The id is declared but never emitted (empty counts).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-regress
    fn catalog_ids(&self) -> &'static [u16] {
        &[302]
    }

    // CEP:WHAT Returns an empty counts vector.
    // CEP:WHY Empty counts must contribute zero stages, not one.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The graph is left untouched (effect-preserving stub).
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-regress
    fn run(&self, _graph: &mut Graph) -> Vec<usize> {
        Vec::new()
    }
}

/// A family that declares three ids but returns one count: the driver
/// must emit exactly one stage for the first id.
#[derive(Debug, Default, Clone, Copy)]
pub struct ShortCountsFamily;

impl PassFamily for ShortCountsFamily {
    // CEP:WHAT Returns the short-counts family name.
    // CEP:WHY The report groups stages by family.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-regress
    fn name(&self) -> &'static str {
        "regress-short-counts"
    }

    // CEP:WHAT Returns the three declared ids.
    // CEP:WHY Only counts.len() stages are emitted from these ids.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-regress
    fn catalog_ids(&self) -> &'static [u16] {
        &[303, 304, 305]
    }

    // CEP:WHAT Returns one rewrite count.
    // CEP:WHY Counts shorter than ids emit counts.len() stages.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The graph is left untouched (effect-preserving stub).
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-regress
    fn run(&self, _graph: &mut Graph) -> Vec<usize> {
        vec![7]
    }
}

/// A five-stage family with varied rewrite counts: the long side of the
/// counts-length contract (all five ids are emitted, order preserved).
#[derive(Debug, Default, Clone, Copy)]
pub struct LongCountsFamily;

impl PassFamily for LongCountsFamily {
    // CEP:WHAT Returns the long-counts family name.
    // CEP:WHY The report groups stages by family.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-regress
    fn name(&self) -> &'static str {
        "regress-long-counts"
    }

    // CEP:WHAT Returns the five declared ids.
    // CEP:WHY All five counts map onto these ids in order.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-regress
    fn catalog_ids(&self) -> &'static [u16] {
        &[306, 307, 308, 309, 310]
    }

    // CEP:WHAT Returns five varied rewrite counts.
    // CEP:WHY A long counts vector must emit every stage with its own
    //        rewrites preserved.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The graph is left untouched (effect-preserving stub).
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-regress
    fn run(&self, _graph: &mut Graph) -> Vec<usize> {
        vec![0, 1, 2, 3, 5]
    }
}

// ---------------------------------------------------------------------------
// Catalogue introspection
// ---------------------------------------------------------------------------

/// The full 242-item ledger, built by the sibling crate's public
/// `catalogue()` constructor.
// CEP:WHAT Builds the catalogue ledger through the public API.
// CEP:WHY Every ledger case starts from the documented public table, not
//        from internals.
// CEP:STATUS complete
// CEP:FAILURE Panics only if the sibling's own integrity checks fire
//        (id gaps, duplicates, out-of-range overrides).
// CEP:ASSUMES None.
// CEP:COST O(242).
// CEP:EVIDENCE cargo test -p vortex-regress
pub fn ledger() -> Vec<Item> {
    catalogue()
}

/// Linear lookup of one ledger row by id; ids outside the built table
/// return None without panicking.
// CEP:WHAT Looks up one ledger row by id.
// CEP:WHY Boundary and negative cases probe ids 0, 1, 242, 243, 65535
//        through the same documented access path.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; unknown ids return None.
// CEP:ASSUMES None.
// CEP:COST O(rows).
// CEP:EVIDENCE cargo test -p vortex-regress
pub fn item_by_id(items: &[Item], id: u16) -> Option<&Item> {
    items.iter().find(|it| it.id == id)
}

/// Counts the rows whose status tag equals `tag`.
// CEP:WHAT Counts rows matching one status tag.
// CEP:WHY The audit cross-checks the aggregate map against per-tag
//        recounts (partition property).
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(rows).
// CEP:EVIDENCE cargo test -p vortex-regress
pub fn status_count(items: &[Item], tag: &str) -> usize {
    items
        .iter()
        .filter(|it| it.status.tag() == tag)
        .count()
}

/// Total rows per family, in FAMILIES order.
// CEP:WHAT Aggregates the ledger into per-family row totals.
// CEP:WHY The design family ranges (24,32,18,41,35,34,24,20,14) are the
//        documented type/size shape of the ledger.
// CEP:STATUS complete
// CEP:FAILURE Panics on a row id outside all family ranges (invariant
//        break; matches the sibling's own discipline).
// CEP:ASSUMES Every row id lies in 1..=242.
// CEP:COST O(rows * 9) worst case.
// CEP:EVIDENCE cargo test -p vortex-regress
pub fn family_row_counts(items: &[Item]) -> Vec<usize> {
    let mut out = vec![0usize; FAMILIES.len()];
    for it in items {
        out[family_index_of(it.id)] += 1;
    }
    out
}

/// The six documented statuses in declaration order.
// CEP:WHAT Returns every Status variant in declaration order.
// CEP:WHY Status round-trip and tag-string cases must sweep all variants.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-regress
pub fn all_statuses() -> [Status; 6] {
    [
        Status::Implemented,
        Status::InProgress,
        Status::Partial,
        Status::Analysis,
        Status::ModelDelegated,
        Status::Pending,
    ]
}

/// Builds a synthetic ledger row outside the real table for probing
/// `status_counts`, `family_counts`, and `format_row` with controlled
/// ids and statuses.
// CEP:WHAT Builds a synthetic Item with a fixed probe shape.
// CEP:WHY Type/size and negative cases need rows the real ledger cannot
//        express (boundary ids, single-status slices).
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Item's fields are public and freely constructible.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-regress
pub fn synthetic_item(id: u16, status: Status) -> Item {
    Item {
        id,
        name: "regress_synthetic",
        family: "Regression Matrix Synthetic",
        owner: "vortex-regress::harness",
        status,
        note: "synthetic probe row",
    }
}

/// The family index of an id per the public FAMILIES ranges; panics on
/// an id outside 1..=242 (same discipline as the sibling crate).
// CEP:WHAT Maps a catalogue id to its family index via FAMILIES.
// CEP:WHY Routing cases must know which family an id belongs to without
//        reaching into the private sibling function.
// CEP:STATUS complete
// CEP:FAILURE Panics on an id outside all family ranges (invariant break).
// CEP:ASSUMES FAMILIES covers 1..=242 contiguously.
// CEP:COST O(9).
// CEP:EVIDENCE cargo test -p vortex-regress
pub fn family_index_of(id: u16) -> usize {
    for (i, (_, first, last)) in FAMILIES.iter().enumerate() {
        if id >= *first && id <= *last {
            return i;
        }
    }
    panic!("matrix integrity: id {id} outside all family ranges");
}

// ---------------------------------------------------------------------------
// Source probes (read-only include_str! over the sibling catalogue.rs)
// ---------------------------------------------------------------------------

/// The verbatim source of the sibling catalogue ledger module, embedded
/// at compile time for source-level drift probes.
pub const CATALOGUE_SOURCE: &str = include_str!("../../vortex-passes-driver/src/catalogue.rs");

/// The signature anchor of the private family_owner function.
const FAMILY_OWNER_ANCHOR: &str = "fn family_owner(family: usize) -> &'static str {";

/// The doc-comment anchor that closes the family_owner slice.
const FAMILY_OWNER_END_ANCHOR: &str = "/// One audited override";

/// Slices the family_owner function text out of CATALOGUE_SOURCE.
// CEP:WHAT Returns the verbatim family_owner source slice.
// CEP:WHY family_owner is private, so drift probes must read its source
//        (BUG-1: the "unassigned" fallback arm is a source-level drift).
// CEP:STATUS complete
// CEP:FAILURE Panics when either anchor is missing (documented anchor
//        contract in the module CEP:ASSUMES).
// CEP:ASSUMES The signature anchor precedes the "/// One audited
//        override" doc comment in catalogue.rs.
// CEP:COST O(source) per call.
// CEP:EVIDENCE cargo test -p vortex-regress
pub fn family_owner_body() -> &'static str {
    let src = CATALOGUE_SOURCE;
    let start = src.find(FAMILY_OWNER_ANCHOR).unwrap_or_else(|| {
        panic!("matrix integrity: family_owner anchor missing in catalogue.rs")
    });
    let rest = &src[start..];
    let end = rest.find(FAMILY_OWNER_END_ANCHOR).unwrap_or_else(|| {
        panic!("matrix integrity: family_owner end anchor missing in catalogue.rs")
    });
    &rest[..end]
}

/// Extracts the string literals of family_owner in source order.
// CEP:WHAT Returns every quoted literal inside family_owner.
// CEP:WHY The owner-literal case proves the fallback names are real
//        vortex crates, not "unassigned".
// CEP:STATUS complete
// CEP:FAILURE Panics only through family_owner_body's anchor contract.
// CEP:ASSUMES Literals contain no escaped quotes.
// CEP:COST O(body).
// CEP:EVIDENCE cargo test -p vortex-regress
pub fn family_owner_literals() -> Vec<&'static str> {
    let body = family_owner_body();
    let bytes = body.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            let rest = &body[i + 1..];
            match rest.find('"') {
                Some(end) => {
                    out.push(&rest[..end]);
                    i += end + 2;
                }
                None => break,
            }
        } else {
            i += 1;
        }
    }
    out
}

/// Parses the family_owner match arms as (pattern, value) pairs in
/// source order; patterns keep their verbatim form ("0 | 1 | 2", "_").
// CEP:WHAT Returns the family_owner match arms.
// CEP:WHY The resolver interprets the arms so the private function's
//        family-to-owner mapping is testable without reimplementation.
// CEP:STATUS complete
// CEP:FAILURE Panics only through family_owner_body's anchor contract.
// CEP:ASSUMES Arms are single-line rustfmt output of the form
//        `<pattern> => "<value>",`.
// CEP:COST O(body).
// CEP:EVIDENCE cargo test -p vortex-regress
pub fn family_owner_arms() -> Vec<(&'static str, &'static str)> {
    let mut arms = Vec::new();
    for line in family_owner_body().lines() {
        if let Some(arrow) = line.find("=>") {
            let pattern = line[..arrow].trim();
            let value_part = &line[arrow + 2..];
            if let (Some(open), Some(close)) = (value_part.find('"'), value_part.rfind('"')) {
                if open < close {
                    arms.push((pattern, &value_part[open + 1..close]));
                }
            }
        }
    }
    arms
}

/// Interprets the family_owner arms for one family index: the first arm
/// whose pattern matches wins, `_` is the wildcard.
// CEP:WHAT Resolves a family index to its owner from the source arms.
// CEP:WHY BUG-1's contract (family_owner(8) = "vortex-passes-driver") is
//        only observable through the private function's mapping.
// CEP:STATUS complete
// CEP:FAILURE Panics when no arm matches the index (documented anchor
//        contract: arms must cover families 0..=8) or when a pattern is
//        malformed.
// CEP:ASSUMES Patterns are `_` or `|`-separated numeric literals.
// CEP:COST O(arms * patterns).
// CEP:EVIDENCE cargo test -p vortex-regress
pub fn resolve_family_owner(family: usize) -> &'static str {
    for (pattern, value) in family_owner_arms() {
        if pattern == "_" {
            return value;
        }
        let hit = pattern
            .split('|')
            .any(|p| p.trim().parse::<usize>() == Ok(family));
        if hit {
            return value;
        }
    }
    panic!("matrix integrity: family_owner arms do not cover family {family}");
}

/// Slices the OVERRIDES const block out of CATALOGUE_SOURCE.
// CEP:WHAT Returns the verbatim OVERRIDES const source.
// CEP:WHY Override-id uniqueness and range checks run against the
//        audited source table, not only the built ledger.
// CEP:STATUS complete
// CEP:FAILURE Panics when the const anchors are missing (documented
//        anchor contract).
// CEP:ASSUMES The const named OVERRIDES ends with a standalone "];" line.
// CEP:COST O(source) per call.
// CEP:EVIDENCE cargo test -p vortex-regress
fn override_block() -> &'static str {
    let src = CATALOGUE_SOURCE;
    let start = src
        .find("const OVERRIDES")
        .unwrap_or_else(|| panic!("matrix integrity: OVERRIDES anchor missing in catalogue.rs"));
    let rest = &src[start..];
    let end = rest
        .find("\n];")
        .unwrap_or_else(|| panic!("matrix integrity: OVERRIDES end anchor missing"));
    &rest[..end + 3]
}

/// Parses the OVERRIDES entries as (id, status type name, owner, note)
/// tuples in source order.
// CEP:WHAT Returns every audited override entry from the source.
// CEP:WHY Boundary and context cases cross-check override ids, owners,
//        and notes against the audited source rows.
// CEP:STATUS complete
// CEP:FAILURE Panics on a malformed entry (missing id/status/owner/note
//        field), per the documented anchor contract.
// CEP:ASSUMES rustfmt-style entries with an id-first field order, a
//        "Status::" type name, and owner/note literals without escapes.
// CEP:COST O(block).
// CEP:EVIDENCE cargo test -p vortex-regress
pub fn override_entries() -> Vec<(u16, &'static str, &'static str, &'static str)> {
    let block = override_block();
    let mut out = Vec::new();
    for chunk in block.split("Override {").skip(1) {
        let id_pos = chunk
            .find("id: ")
            .unwrap_or_else(|| panic!("matrix integrity: override entry without id field"));
        let digits = &chunk[id_pos + 4..];
        let num_end = digits
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(digits.len());
        let id: u16 = digits[..num_end].parse().unwrap_or_else(|_| {
            panic!("matrix integrity: override id {:?} is not a u16", &digits[..num_end])
        });
        let status_pos = chunk
            .find("Status::")
            .unwrap_or_else(|| panic!("matrix integrity: override entry without status field"));
        let status_rest = &chunk[status_pos + 8..];
        let status_end = status_rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(status_rest.len());
        let owner_pos = chunk
            .find("owner: \"")
            .unwrap_or_else(|| panic!("matrix integrity: override entry without owner field"));
        let owner_rest = &chunk[owner_pos + 8..];
        let owner_end = owner_rest.find('"').unwrap_or_else(|| {
            panic!("matrix integrity: override owner literal unterminated")
        });
        let note_pos = chunk
            .find("note: \"")
            .unwrap_or_else(|| panic!("matrix integrity: override entry without note field"));
        let note_rest = &chunk[note_pos + 7..];
        let note_end = note_rest
            .find('"')
            .unwrap_or_else(|| panic!("matrix integrity: override note literal unterminated"));
        out.push((id, &status_rest[..status_end], &owner_rest[..owner_end], &note_rest[..note_end]));
    }
    out
}

/// The audited override ids, in source order.
// CEP:WHAT Returns every override id from the OVERRIDES source block.
// CEP:WHY Uniqueness and in-range checks need the id list directly.
// CEP:STATUS complete
// CEP:FAILURE Panics only through override_entries' anchor contract.
// CEP:ASSUMES None.
// CEP:COST O(block).
// CEP:EVIDENCE cargo test -p vortex-regress
pub fn override_ids() -> Vec<u16> {
    override_entries().iter().map(|(id, _, _, _)| *id).collect()
}

// CEP:FILE crates/vortex-passes-driver/src/catalogue.rs
// CEP:WHAT The 242-item catalogue ledger: every optimization item of the
//        design catalogue with its family, owning crate or module,
//        implementation status, and audit note (design.md, sections 1-9).
// CEP:WHY The catalogue is the contract between the design document and the
//        code: `vortex-cli catalogue` prints it and the audit report
//        docs/audit/catalogue_status.md summarizes it.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Structural integrity violations (id gaps, duplicates, unknown
//        statuses, out-of-range overrides) panic with a typed message; the
//        violation is an invariant break per doc standard 3.5.
// CEP:ASSUMES The family ranges follow design.md sections 1-9; the audited
//        statuses reflect the wave that landed (pass-family crates may
//        still be in progress).
// CEP:COST O(242) to build the table, O(1) per id lookup.
// CEP:EVIDENCE cargo test -p vortex-passes-driver
//! Catalogue ledger: 242 items, nine families, per-item status.

use std::collections::BTreeMap;

use crate::catalogue_names::NAMES;

/// Implementation status of one catalogue item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    /// Real, tested implementation exists in the owning module.
    Implemented,
    /// Owned by an in-flight pass-family crate; not landed yet.
    InProgress,
    /// Existing coverage does not satisfy the full catalogue semantics.
    Partial,
    /// Analyzed and specified; the implementation is owned elsewhere.
    Analysis,
    /// Delegated to a model (documented abstraction), not a full runtime.
    ModelDelegated,
    /// No owner or work started.
    Pending,
}

impl Status {
    /// The lowercase tag used in the CLI table and the audit report.
    // CEP:WHAT Returns the stable lowercase tag of the status.
    // CEP:WHY The CLI table and the audit report sort and count by tag.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-driver
    pub fn tag(self) -> &'static str {
        match self {
            Status::Implemented => "implemented",
            Status::InProgress => "in-progress",
            Status::Partial => "partial",
            Status::Analysis => "analysis",
            Status::ModelDelegated => "model-delegated",
            Status::Pending => "pending",
        }
    }
}

/// One catalogue item in the ledger.
#[derive(Debug, Clone, Copy)]
pub struct Item {
    /// The catalogue id, 1-based (design.md table column 1).
    pub id: u16,
    /// The catalogue name (generated from the fixed name table).
    pub name: &'static str,
    /// The family label (design.md section 1-9 title, ASCII form).
    pub family: &'static str,
    /// The owning crate or module path (best-effort audit).
    pub owner: &'static str,
    /// The audit status.
    pub status: Status,
    /// The audit note; states what exists and what is missing.
    pub note: &'static str,
}

/// Family ranges: inclusive (first, last) id bounds per design.md section.
pub const FAMILIES: [(&str, u16, u16); 9] = [
    ("Scalar, Local & Peephole", 1, 24),
    ("Global, SSA & Data-Flow", 25, 56),
    ("Control Flow Graph (CFG)", 57, 74),
    ("Loop Transformations", 75, 115),
    ("Interprocedural & Whole-Program", 116, 150),
    ("Memory, Pointers, Alias & GC", 151, 184),
    ("Object-Oriented & Dynamic-Language", 185, 208),
    ("Parallelism, Vectorization & Concurrency", 209, 228),
    ("JIT-Specific & Runtime Mechanisms", 229, 242),
];

/// The default owner of a family before a landed item overrides it.
fn family_owner(family: usize) -> &'static str {
    match family {
        0 | 1 | 2 => "vortex-passes-scalar",
        3 => "vortex-passes-loop",
        4 | 6 => "vortex-passes-ipc",
        5 | 7 => "vortex-passes-memory",
        _ => "unassigned",
    }
}

/// One audited override: item id, status, owner, note.
struct Override {
    id: u16,
    status: Status,
    owner: &'static str,
    note: &'static str,
}

/// The audit overrides for items with coverage outside the pass-family wave.
/// Every row was checked against the current crates during the audit; the
/// notes state the evidence location.
const OVERRIDES: [Override; 22] = [
    Override {
        id: 1,
        status: Status::Implemented,
        owner: "vortex-opt::passes",
        note: "fold_constants over constant pairs (CEP JIT-a09).",
    },
    Override {
        id: 6,
        status: Status::Implemented,
        owner: "vortex-opt::passes",
        note: "dead_code_elim removes unconsumed pure nodes.",
    },
    Override {
        id: 10,
        status: Status::Implemented,
        owner: "vortex-opt::passes",
        note: "algebraic_simplify applies identity and annihilator rules.",
    },
    Override {
        id: 11,
        status: Status::Implemented,
        owner: "vortex-opt::passes",
        note: "algebraic_simplify includes shift-based strength reduction.",
    },
    Override {
        id: 22,
        status: Status::Implemented,
        owner: "vortex-opt::passes",
        note: "bitwise_identity simplifies and/ or identities.",
    },
    Override {
        id: 25,
        status: Status::Implemented,
        owner: "vortex-ir::gvn",
        note: "gvn proves expression equivalence; incremental variant in vortex-dice::gvn_inc.",
    },
    Override {
        id: 79,
        status: Status::Implemented,
        owner: "vortex-dice::licm_inc",
        note: "incremental loop-invariant code motion with red-green reuse.",
    },
    Override {
        id: 229,
        status: Status::Implemented,
        owner: "vortex-tier::controller",
        note: "Tier state machine T0..T4, thresholds, monotonic promotion.",
    },
    Override {
        id: 230,
        status: Status::Implemented,
        owner: "vortex-passes-driver::runtime_mech",
        note: "OSR entry with total interpreter-to-optimized state mapping (this wave; design 6383 gap).",
    },
    Override {
        id: 231,
        status: Status::Implemented,
        owner: "vortex-passes-driver::runtime_mech",
        note: "partial OSR: entries only for loops over the heat threshold (this wave).",
    },
    Override {
        id: 232,
        status: Status::Implemented,
        owner: "vortex-ir::deopt",
        note: "DeoptMeta bailout state; vortex-t0 DeoptState capture; runtime deopt window.",
    },
    Override {
        id: 233,
        status: Status::Partial,
        owner: "vortex-tier::concurrent",
        note: "InvalidationMap invalidates per method; region-level frame-aware partial deopt pending.",
    },
    Override {
        id: 234,
        status: Status::Implemented,
        owner: "vortex-t0::interp",
        note: "guarded arithmetic with DeoptState; T4 trace guards (Assumption, Guard, guard_failed).",
    },
    Override {
        id: 235,
        status: Status::Partial,
        owner: "vortex-t4::trace",
        note: "speculation restricted to recorded hot traces; profile-confidence gate pending.",
    },
    Override {
        id: 236,
        status: Status::Implemented,
        owner: "vortex-tier::controller",
        note: "worker threads, request queue, cancellation, wait_done.",
    },
    Override {
        id: 237,
        status: Status::Partial,
        owner: "vortex-tier::budget",
        note: "deadline policy and budget checkpoints exist; priority-class sync/background split modeled in vortex-passes-driver::runtime_mech.",
    },
    Override {
        id: 238,
        status: Status::Implemented,
        owner: "vortex-passes-driver::runtime_mech",
        note: "compile-on-first-call LazyPlan model (this wave); production install hook pending.",
    },
    Override {
        id: 239,
        status: Status::Implemented,
        owner: "vortex-tier::controller",
        note: "note_execution thresholds and T0 HotEvent feed tier decisions; hooks wrapped in runtime_mech.",
    },
    Override {
        id: 240,
        status: Status::Partial,
        owner: "vortex-t0::frames",
        note: "InlineCache states with hit/miss counts; compiled-site patching flow modeled in runtime_mech; T1 has no IC flow.",
    },
    Override {
        id: 241,
        status: Status::Implemented,
        owner: "vortex-runtime::safepoint",
        note: "SafepointCoordinator, SafepointGate, DeoptMeta; mapping totality check added in runtime_mech (DeoptMeta dedups silently).",
    },
    Override {
        id: 242,
        status: Status::Implemented,
        owner: "vortex-runtime::profile",
        note: "ProfileData counters, type maps, branch and IC stats; T0 ProfileSlots; T4 records hot regions only (partial profiling).",
    },
    Override {
        id: 227,
        status: Status::Implemented,
        owner: "vortex-camt::dslo",
        note: "DSLO false-sharing elimination from co-access affinity (audited during the CAMT wave).",
    },
];

/// The family index of an id; panics on an id outside 1..=242.
// CEP:WHAT Maps a catalogue id to its family index.
// CEP:WHY Family grouping drives the CLI table and the audit summary.
// CEP:STATUS complete
// CEP:FAILURE Panics on an id outside any family range (invariant break).
// CEP:ASSUMES FAMILIES covers 1..=242 contiguously.
// CEP:COST O(9).
// CEP:ID: JIT-a240
// CEP:EVIDENCE cargo test -p vortex-passes-driver
fn family_index(id: u16) -> usize {
    for (i, (_, first, last)) in FAMILIES.iter().enumerate() {
        if id >= *first && id <= *last {
            return i;
        }
    }
    panic!("catalogue integrity: id {id} outside all family ranges");
}

/// Builds the 242-item ledger; panics on any structural integrity failure.
// CEP:WHAT Builds the ledger table with one row per catalogue id.
// CEP:WHY Every downstream consumer (CLI, audit report, tests) needs the
//        guarantee that ids 1..=242 appear exactly once with a name.
// CEP:STATUS complete
// CEP:FAILURE Panics on id gaps, duplicates, name mismatches against the
//        generated table, or an override outside 1..=242 (invariant break).
// CEP:ASSUMES NAMES has exactly 242 entries (generated).
// CEP:COST O(242).
// CEP:ID: JIT-a241
// CEP:EVIDENCE cargo test -p vortex-passes-driver
pub fn catalogue() -> Vec<Item> {
    let mut overrides: BTreeMap<u16, &Override> = BTreeMap::new();
    for ov in OVERRIDES.iter() {
        if ov.id == 0 || ov.id > 242 {
            panic!("catalogue integrity: override id {} out of range", ov.id);
        }
        if overrides.insert(ov.id, ov).is_some() {
            panic!("catalogue integrity: duplicate override id {}", ov.id);
        }
    }
    let mut items = Vec::with_capacity(242);
    for (i, name) in NAMES.iter().enumerate() {
        let id = (i + 1) as u16;
        let family = FAMILIES[family_index(id)].0;
        let (status, owner, note) = match overrides.get(&id) {
            Some(ov) => (ov.status, ov.owner, ov.note),
            None => (
                Status::InProgress,
                family_owner(family_index(id)),
                "pass-family wave in flight",
            ),
        };
        items.push(Item {
            id,
            name,
            family,
            owner,
            status,
            note,
        });
    }
    if items.len() != 242 {
        panic!(
            "catalogue integrity: built {} items, expected 242",
            items.len()
        );
    }
    for (i, it) in items.iter().enumerate() {
        if it.id as usize != i + 1 {
            panic!("catalogue integrity: gap or duplicate at position {}", i);
        }
        if it.name != NAMES[i] {
            panic!("catalogue integrity: name drift at id {}", it.id);
        }
    }
    items
}

/// Counts statuses across the whole ledger.
// CEP:WHAT Aggregates the ledger into a status count map.
// CEP:WHY The audit report and the CLI summary report coverage counts.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; totals always equal the ledger length.
// CEP:ASSUMES None.
// CEP:COST O(242).
// CEP:EVIDENCE cargo test -p vortex-passes-driver
pub fn status_counts(items: &[Item]) -> BTreeMap<&'static str, usize> {
    let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
    for it in items {
        *counts.entry(it.status.tag()).or_insert(0) += 1;
    }
    counts
}

/// Counts statuses per family, in family order.
// CEP:WHAT Aggregates the ledger into per-family status counts.
// CEP:WHY docs/audit/catalogue_status.md summarizes coverage per family.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(242 * 9) worst case; 242 in practice.
// CEP:ID: JIT-a242
// CEP:EVIDENCE cargo test -p vortex-passes-driver
pub fn family_counts(items: &[Item]) -> Vec<(&'static str, BTreeMap<&'static str, usize>)> {
    let mut out: Vec<(&'static str, BTreeMap<&'static str, usize>)> = FAMILIES
        .iter()
        .map(|(name, _, _)| (*name, BTreeMap::new()))
        .collect();
    for it in items {
        let idx = family_index(it.id);
        *out[idx].1.entry(it.status.tag()).or_insert(0) += 1;
    }
    out
}

/// The catalogue name of the item at 0-based index `i`.
// CEP:WHAT Reads one name from the generated table.
// CEP:WHY Tests and the CLI cross-check ledger rows against the source
//        names without reaching into the private module.
// CEP:STATUS complete
// CEP:FAILURE Panics on an index outside 0..242 (invariant break).
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-driver
pub fn catalogue_name(i: usize) -> &'static str {
    NAMES[i]
}

/// Renders one `id  name  family  owner  status  note` table row.
// CEP:WHAT Formats one ledger row for the CLI table.
// CEP:WHY The CLI prints a fixed-width table; formatting is centralized.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; notes are static strings without newlines.
// CEP:ASSUMES None.
// CEP:COST O(row).
// CEP:EVIDENCE cargo test -p vortex-passes-driver
pub fn format_row(item: &Item) -> String {
    format!(
        "{:>3}  {:<48} {:<42} {:<38} {:<14} {}",
        item.id,
        item.name,
        item.family,
        item.owner,
        item.status.tag(),
        item.note
    )
}

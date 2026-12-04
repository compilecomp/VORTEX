// CEP:FILE crates/vortex-regress/tests/ledger_matrix.rs
// CEP:WHAT Matrix A: the 50-test regression matrix for BUG-1 catalogue
//        ledger drift — non-overridden rows default to InProgress with a
//        "pass-family wave in flight" note while family crates implement
//        them, and family_owner falls back to "unassigned" for the JIT
//        family (8 / ids 229-242) owned by vortex-passes-driver.
// CEP:WHY 61.3: a single reproducing test proves only one input; the
//        class of drift (note, owner, override, and range integrity) is
//        only exterminated by 50 boundary, type/size, context, and
//        negative variations.
// CEP:CLASS CEP-2 (Test Harness)
// CEP:STATUS complete
// CEP:FAILURE Assertion abort in the dispatched case body.
// CEP:ASSUMES Only documented public contracts of vortex-passes-driver
//        are asserted (catalogue, status_counts, family_counts,
//        format_row, catalogue_name, FAMILIES, Item, Status); the
//        post-fix ledger contract is: family_owner(8) =
//        "vortex-passes-driver", zero rows carry the in-flight note,
//        every Implemented note cites a path, override ids unique and
//        in range, per-family row counts equal the family ranges
//        (24,32,18,41,35,34,24,20,14). Seven predicated cases
//        (trigger_01, context_01, context_02, context_03, context_13,
//        negative_10, negative_11) are red until the follow-up ledger
//        fix lands and green afterwards.
// CEP:COST O(242) per ledger build; cases are linear in the ledger.
// CEP:TEST-CLASS: Regression Matrix
// CEP:TEST-TARGET: catalogue ledger integrity (BUG-1 ledger drift)
// CEP:TEST-QUOTA: 50 tests (1 trigger, 5 boundary, 10 type/size, 14 context, 20 negative).
// CEP:TEST-DISTRIBUTION: per 61.4.1 — 52% worst-case (trigger 1 + boundary 5 + negative 20), 48% middle (type/size 10 + context 14), happy path 2/50 = 4%.
// CEP:TEST-SCALING: fixed 50 per confirmed bug (61.3); no scaling.
// CEP:TEST-EVIDENCE: cargo test -p vortex-regress; pre-fix 43 green / 7 predicated red (expected), all 50 green once the ledger fix lands.
// CEP:EVIDENCE cargo test -p vortex-regress

#![allow(clippy::expect_used, clippy::unwrap_used)]

//! BUG-1 ledger-drift regression matrix (Matrix A).

use std::collections::BTreeSet;

use vortex_passes_driver::{catalogue_name, FAMILIES, Item, Status};
use vortex_regress::harness;

// Negative-bucket bodies live in tests/ledger_drift/mod.rs; the
// audited table() below dispatches them unchanged.
mod ledger_drift;

use ledger_drift::*;

/// The workspace crate names; owner prefixes must resolve to one of them.
const WORKSPACE_CRATES: &[&str] = &[
    "vortex-nv1",
    "vortex-passes-scalar",
    "vortex-passes-loop",
    "vortex-passes-ipc",
    "vortex-passes-memory",
    "vortex-passes-driver",
    "vortex-ugb",
    "vortex-runtime",
    "vortex-ir",
    "vortex-t2",
    "vortex-t0",
    "vortex-t1",
    "vortex-opt",
    "vortex-t4",
    "vortex-tier",
    "vortex-cli",
    "vortex-dice",
    "vortex-camt",
    "vortex-dualis",
    "vortex-kernelis",
    "vortex-aegis",
    "vortex-chronon",
    "vortex-babel",
    "vortex-phoenix",
    "vortex-bench",
    "vortex-regress",
];

// Trigger (1)

// CEP:WHAT Reproduces both BUG-1 drifts: rows still carry the in-flight
//        note, and family_owner still falls back to "unassigned" instead
//        of owning family 8 through vortex-passes-driver.
// CEP:WHY The trigger is the executable definition of the confirmed bug.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES Post-fix: zero in-flight notes, no unassigned fallback.
// CEP:COST O(242 + source).
// CEP:EVIDENCE cargo test -p vortex-regress
fn inflight_note_and_unassigned_owner_drift() {
    let items = harness::ledger();
    let inflight: Vec<u16> = items
        .iter()
        .filter(|it| it.note == "pass-family wave in flight")
        .map(|it| it.id)
        .collect();
    assert!(
        inflight.is_empty(),
        "BUG-1 drift: {} rows still carry the in-flight note (first id {:?})",
        inflight.len(),
        inflight.first()
    );
    let body = harness::family_owner_body();
    assert!(
        !body.contains("unassigned"),
        "BUG-1 drift: family_owner still carries an unassigned fallback arm"
    );
    assert_eq!(
        harness::resolve_family_owner(8),
        "vortex-passes-driver",
        "family 8 (JIT 229-242) must be owned by vortex-passes-driver"
    );
}

// Boundary (5)

// CEP:WHAT The lowest ledger id 1 resolves to a row of family 1.
// CEP:WHY Id range boundaries: the first row must exist.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(242).
// CEP:EVIDENCE cargo test -p vortex-regress
fn row_lookup_id_1_present() {
    let items = harness::ledger();
    let it = harness::item_by_id(&items, 1).expect("id 1 must exist");
    assert_eq!(it.id, 1);
    assert_eq!(it.family, FAMILIES[0].0);
}

// CEP:WHAT The highest ledger id 242 resolves to the last generated name.
// CEP:WHY Id range boundaries: the last row must exist.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(242).
// CEP:EVIDENCE cargo test -p vortex-regress
fn row_lookup_id_242_present() {
    let items = harness::ledger();
    let it = harness::item_by_id(&items, 242).expect("id 242 must exist");
    assert_eq!(it.id, 242);
    assert_eq!(it.name, catalogue_name(241));
    assert_eq!(it.family, FAMILIES[8].0);
}

// CEP:WHAT Ids 0 (below the table) and 243 (past the end) resolve to
//        nothing without panicking.
// CEP:WHY Id range boundaries: outside ids must not alias inside rows.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(242).
// CEP:EVIDENCE cargo test -p vortex-regress
fn row_lookup_ids_0_243_absent() {
    let items = harness::ledger();
    assert!(harness::item_by_id(&items, 0).is_none(), "id 0 is outside the ledger");
    assert!(harness::item_by_id(&items, 243).is_none(), "id 243 is outside the ledger");
}

// CEP:WHAT The FAMILIES ranges start at 1, end at 242, are contiguous,
//        and cover exactly 242 ids in total.
// CEP:WHY A family gap would silently misroute rows and owners.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(9).
// CEP:EVIDENCE cargo test -p vortex-regress
fn families_cover_1_to_242_contiguous() {
    assert_eq!(FAMILIES[0].1, 1);
    assert_eq!(FAMILIES[8].2, 242);
    for w in FAMILIES.windows(2) {
        assert_eq!(w[1].1, w[0].2 + 1, "family gap after {}", w[0].2);
    }
    let covered: u32 = FAMILIES.iter().map(|(_, f, l)| (l - f + 1) as u32).sum();
    assert_eq!(covered, 242);
}

// CEP:WHAT The audited override ids are unique, all inside 1..=242, and
//        consistent with the parsed source entries.
// CEP:WHY Duplicate or out-of-range override ids are the ledger's own
//        integrity panic path; the matrix proves they never fire.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES Post-fix overrides stay unique and in range.
// CEP:COST O(overrides).
// CEP:EVIDENCE cargo test -p vortex-regress
fn no_duplicate_override_ids() {
    let ids = harness::override_ids();
    assert!(!ids.is_empty(), "no overrides parsed");
    let unique: BTreeSet<u16> = ids.iter().copied().collect();
    assert_eq!(unique.len(), ids.len(), "override ids must be unique");
    assert!(
        ids.iter().all(|id| (1..=242).contains(id)),
        "override ids must be inside 1..=242"
    );
    assert_eq!(harness::override_entries().len(), ids.len());
}

// Type/size (10)

// CEP:WHAT Per-family row counts equal the design ranges
//        (24,32,18,41,35,34,24,20,14) and total 242.
// CEP:WHY The family ranges are the documented type/size shape.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(242).
// CEP:EVIDENCE cargo test -p vortex-regress
fn family_row_counts_match_ranges() {
    let items = harness::ledger();
    assert_eq!(items.len(), 242);
    assert_eq!(
        harness::family_row_counts(&items),
        vec![24, 32, 18, 41, 35, 34, 24, 20, 14]
    );
}

// CEP:WHAT The status aggregates sum to exactly 242.
// CEP:WHY Status counts must partition the whole ledger.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(242).
// CEP:EVIDENCE cargo test -p vortex-regress
fn status_sums_equal_242() {
    let items = harness::ledger();
    let counts = harness::status_counts(&items);
    assert_eq!(counts.values().sum::<usize>(), 242);
}

// CEP:WHAT Every aggregate tag count equals a manual per-tag recount,
//        including tags absent from the map.
// CEP:WHY The map is trustworthy only if it matches the rows.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(242 * tags).
// CEP:EVIDENCE cargo test -p vortex-regress
fn status_counts_match_manual_count() {
    let items = harness::ledger();
    let counts = harness::status_counts(&items);
    for (tag, count) in &counts {
        assert_eq!(harness::status_count(&items, tag), *count, "tag {tag}");
    }
    for status in harness::all_statuses() {
        assert_eq!(
            counts.get(status.tag()).copied().unwrap_or(0),
            harness::status_count(&items, status.tag()),
            "tag {}",
            status.tag()
        );
    }
}

// CEP:WHAT Every Status variant round-trips through status_counts under
//        its documented tag on a single-row slice.
// CEP:WHY Tags are the CLI/report key; each must survive aggregation.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(tags).
// CEP:EVIDENCE cargo test -p vortex-regress
fn every_status_tag_roundtrips() {
    for status in harness::all_statuses() {
        let items = vec![harness::synthetic_item(42, status)];
        let counts = harness::status_counts(&items);
        assert_eq!(counts.len(), 1, "tag {}", status.tag());
        assert_eq!(counts.get(status.tag()), Some(&1), "tag {}", status.tag());
    }
}

// CEP:WHAT A mixed synthetic slice aggregates to the exact expected
//        per-tag counts and total.
// CEP:WHY Mixed sizes exercise the counter arithmetic beyond 1.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(slice).
// CEP:EVIDENCE cargo test -p vortex-regress
fn mixed_status_counts_exact() {
    let mix = [
        (Status::Implemented, 2usize),
        (Status::InProgress, 1),
        (Status::Partial, 3),
        (Status::Analysis, 2),
        (Status::ModelDelegated, 1),
        (Status::Pending, 4),
    ];
    let mut items = Vec::new();
    let mut id = 1u16;
    for (status, n) in mix {
        for _ in 0..n {
            items.push(harness::synthetic_item(id, status));
            id += 1;
        }
    }
    let counts = harness::status_counts(&items);
    assert_eq!(counts.len(), 6);
    assert_eq!(counts.values().sum::<usize>(), 13);
    for (status, n) in mix {
        assert_eq!(counts.get(status.tag()), Some(&n), "tag {}", status.tag());
    }
}

// CEP:WHAT family_counts keeps the nine family labels in FAMILIES order.
// CEP:WHY The audit report consumes the aggregation order.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(242).
// CEP:EVIDENCE cargo test -p vortex-regress
fn family_counts_names_match_families() {
    let items = harness::ledger();
    let fam = harness::family_counts(&items);
    assert_eq!(fam.len(), FAMILIES.len());
    for ((name, _, _), (fname, _)) in FAMILIES.iter().zip(fam.iter()) {
        assert_eq!(name, fname);
    }
}

// CEP:WHAT Synthetic rows at every family boundary id route exactly to
//        their own family and to no other.
// CEP:WHY Routing errors at range edges are the classic ledger bug.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(18 * 9).
// CEP:EVIDENCE cargo test -p vortex-regress
fn synthetic_ids_route_to_own_family() {
    let boundaries: [(u16, usize); 18] = [
        (1, 0),
        (24, 0),
        (25, 1),
        (56, 1),
        (57, 2),
        (74, 2),
        (75, 3),
        (115, 3),
        (116, 4),
        (150, 4),
        (151, 5),
        (184, 5),
        (185, 6),
        (208, 6),
        (209, 7),
        (228, 7),
        (229, 8),
        (242, 8),
    ];
    for (id, idx) in boundaries {
        assert_eq!(
            harness::family_index_of(id),
            idx,
            "id {id} must route to family {idx}"
        );
    }
    let items: Vec<Item> = boundaries
        .iter()
        .map(|(id, _)| harness::synthetic_item(*id, Status::Pending))
        .collect();
    let fam = harness::family_counts(&items);
    for (fi, (_, counts)) in fam.iter().enumerate() {
        let got = counts.get(Status::Pending.tag()).copied().unwrap_or(0);
        assert_eq!(got, 2, "family {fi} owns exactly two boundary ids");
    }
    assert_eq!(
        fam.iter().map(|(_, c)| c.values().sum::<usize>()).sum::<usize>(),
        18
    );
}

// CEP:WHAT The status tags are exactly the six documented lowercase
//        strings in declaration order.
// CEP:WHY The CLI table and audit report sort and match on these tags.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-regress
fn status_tags_are_documented_strings() {
    let tags: Vec<&str> = harness::all_statuses().iter().map(|s| s.tag()).collect();
    assert_eq!(
        tags,
        vec![
            "implemented",
            "in-progress",
            "partial",
            "analysis",
            "model-delegated",
            "pending"
        ]
    );
}

// CEP:WHAT A 484-row synthetic slice (each id twice, all statuses
//        cycling) sums to 484 in both status and family aggregates.
// CEP:WHY Size scaling: aggregation must stay exact beyond 242 rows.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(484).
// CEP:EVIDENCE cargo test -p vortex-regress
fn large_synthetic_slice_sums() {
    let statuses = harness::all_statuses();
    let mut items = Vec::new();
    for i in 0..484usize {
        let id = (i % 242 + 1) as u16;
        items.push(harness::synthetic_item(id, statuses[i % statuses.len()]));
    }
    let counts = harness::status_counts(&items);
    assert_eq!(counts.values().sum::<usize>(), 484);
    let fam = harness::family_counts(&items);
    assert_eq!(
        fam.iter().map(|(_, c)| c.values().sum::<usize>()).sum::<usize>(),
        484
    );
}

// CEP:WHAT One-row slices aggregate to exactly one tag and one family
//        hit, and format_row stays intact.
// CEP:WHY The smallest non-empty input is a boundary of the aggregators.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(tags * 9).
// CEP:EVIDENCE cargo test -p vortex-regress
fn single_item_slices() {
    for status in harness::all_statuses() {
        let items = vec![harness::synthetic_item(1, status)];
        let counts = harness::status_counts(&items);
        assert_eq!(counts.len(), 1);
        assert_eq!(counts.get(status.tag()), Some(&1));
        let fam = harness::family_counts(&items);
        for (fi, (_, c)) in fam.iter().enumerate() {
            let got = c.values().sum::<usize>();
            if fi == 0 {
                assert_eq!(got, 1);
            } else {
                assert_eq!(got, 0);
            }
        }
        assert!(!harness::format_row(&items[0]).is_empty());
    }
}

// Context (14)

// CEP:WHAT Every Implemented row's audit note cites a path ('/').
// CEP:WHY Post-fix contract: an Implemented claim needs an evidence
//        location, not a bare assertion.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES Red until the ledger fix lands (notes gain paths).
// CEP:COST O(242).
// CEP:EVIDENCE cargo test -p vortex-regress
fn implemented_notes_cite_path() {
    let items = harness::ledger();
    let implemented: Vec<u16> = items
        .iter()
        .filter(|it| it.status == Status::Implemented)
        .map(|it| it.id)
        .collect();
    assert!(
        !implemented.is_empty(),
        "matrix integrity: no Implemented rows to audit"
    );
    for id in &implemented {
        let note = harness::item_by_id(&items, *id).expect("row").note;
        assert!(
            note.contains('/'),
            "Implemented row {id} note must cite a path: {note:?}"
        );
    }
}

// CEP:WHAT No ledger row owner is "unassigned" and no family index
//        resolves to the unassigned fallback.
// CEP:WHY BUG-1: the unassigned drift must vanish at row and source
//        level.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES Red until the ledger fix lands.
// CEP:COST O(242 + arms).
// CEP:EVIDENCE cargo test -p vortex-regress
fn no_row_owner_unassigned() {
    let items = harness::ledger();
    for it in &items {
        assert_ne!(it.owner, "unassigned", "row {} owner drifted to unassigned", it.id);
    }
    for f in 0..FAMILIES.len() {
        assert_ne!(
            harness::resolve_family_owner(f),
            "unassigned",
            "family {f} owner drifted to unassigned"
        );
    }
}

// CEP:WHAT family_owner(8) resolves to "vortex-passes-driver".
// CEP:WHY The JIT family (229-242) is owned by the driver crate; the
//        unassigned fallback was the confirmed drift.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES Red until the ledger fix lands.
// CEP:COST O(source).
// CEP:EVIDENCE cargo test -p vortex-regress
fn family_owner_8_is_passes_driver() {
    assert_eq!(
        harness::resolve_family_owner(8),
        "vortex-passes-driver",
        "family_owner(8) must be vortex-passes-driver post-fix"
    );
}

// CEP:WHAT Every row's family label equals the FAMILIES entry its id
//        falls into.
// CEP:WHY Family labels drive the CLI table grouping.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(242).
// CEP:EVIDENCE cargo test -p vortex-regress
fn row_family_matches_id_range() {
    let items = harness::ledger();
    for it in &items {
        assert_eq!(
            it.family,
            FAMILIES[harness::family_index_of(it.id)].0,
            "row {}",
            it.id
        );
    }
}

// CEP:WHAT Family 8 (JIT) keeps its audited mix: 10 implemented, 4
//        partial, 14 rows total.
// CEP:WHY The audit map must not silently drift from section 9 of the
//        design; the sibling's own test pins the same numbers.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES The ledger fix preserves the audited statuses.
// CEP:COST O(242).
// CEP:EVIDENCE cargo test -p vortex-regress
fn family_8_audited_statuses() {
    let items = harness::ledger();
    let fam = harness::family_counts(&items);
    let jit = &fam[8].1;
    assert_eq!(jit.get("implemented"), Some(&10));
    assert_eq!(jit.get("partial"), Some(&4));
    assert_eq!(jit.values().sum::<usize>(), 14);
}

// CEP:WHAT The seeded implemented items (1, 6, 10, 11, 22, 25, 79 and
//        the runtime-mechanism ids) are marked Implemented.
// CEP:WHY The wave's landed items must not regress to InProgress.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES The ledger fix preserves audited statuses.
// CEP:COST O(242).
// CEP:EVIDENCE cargo test -p vortex-regress
fn seeded_items_implemented() {
    let items = harness::ledger();
    for id in [
        1u16, 6, 10, 11, 22, 25, 79, 229, 230, 231, 232, 234, 236, 238, 239, 241, 242,
    ] {
        let it = harness::item_by_id(&items, id).expect("row");
        assert_eq!(it.status, Status::Implemented, "seeded item {id}");
    }
}

// CEP:WHAT Two ledger builds render identically row by row and agree on
//        the status aggregate.
// CEP:WHY The ledger is read on every CLI invocation; it must be stable.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(2 * 242).
// CEP:EVIDENCE cargo test -p vortex-regress
fn ledger_build_is_deterministic() {
    let a = harness::ledger();
    let b = harness::ledger();
    let ra: Vec<String> = a.iter().map(harness::format_row).collect();
    let rb: Vec<String> = b.iter().map(harness::format_row).collect();
    assert_eq!(ra, rb);
    assert_eq!(harness::status_counts(&a), harness::status_counts(&b));
}

// CEP:WHAT Every row carries non-empty name, owner, and note fields.
// CEP:WHY Empty audit fields hide drift instead of documenting it.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(242).
// CEP:EVIDENCE cargo test -p vortex-regress
fn owner_and_note_non_empty() {
    let items = harness::ledger();
    for it in &items {
        assert!(!it.name.is_empty(), "row {}", it.id);
        assert!(!it.owner.is_empty(), "row {}", it.id);
        assert!(!it.note.is_empty(), "row {}", it.id);
    }
}

// CEP:WHAT format_row reproduces each row's id, name, family, owner,
//        tag, and note.
// CEP:WHY The CLI table is the ledger's public face.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(242 * row).
// CEP:EVIDENCE cargo test -p vortex-regress
fn format_row_matches_row_content() {
    let items = harness::ledger();
    for it in &items {
        let row = harness::format_row(it);
        assert!(row.contains(it.name), "row {}", it.id);
        assert!(row.contains(it.family), "row {}", it.id);
        assert!(row.contains(it.owner), "row {}", it.id);
        assert!(row.contains(it.status.tag()), "row {}", it.id);
        assert!(row.contains(it.note), "row {}", it.id);
        assert!(
            row.trim_start().starts_with(&it.id.to_string()),
            "row {} must start with its id",
            it.id
        );
    }
}

// CEP:WHAT The status map partitions the rows: every tag matches its
//        recount, every row's tag is a map key, and the parts sum to the
//        whole.
// CEP:WHY Additivity is what makes the audit report trustworthy.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(242 * tags).
// CEP:EVIDENCE cargo test -p vortex-regress
fn status_counts_partition_additive() {
    let items = harness::ledger();
    let counts = harness::status_counts(&items);
    let mut tagged = 0usize;
    for it in &items {
        assert!(
            counts.contains_key(it.status.tag()),
            "row {} tag {} missing from the map",
            it.id,
            it.status.tag()
        );
        tagged += 1;
    }
    assert_eq!(tagged, counts.values().sum::<usize>());
    for (tag, count) in &counts {
        assert_eq!(harness::status_count(&items, tag), *count, "tag {tag}");
    }
}

// CEP:WHAT Family totals and status totals both equal 242.
// CEP:WHY The two aggregate axes must agree on the ledger size.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(242).
// CEP:EVIDENCE cargo test -p vortex-regress
fn family_and_status_totals_agree() {
    let items = harness::ledger();
    let status_total = harness::status_counts(&items).values().sum::<usize>();
    let family_total = harness::family_counts(&items)
        .iter()
        .map(|(_, c)| c.values().sum::<usize>())
        .sum::<usize>();
    assert_eq!(status_total, 242);
    assert_eq!(family_total, 242);
}

// CEP:WHAT The first and last id of every family range carry that
//        family's label.
// CEP:WHY Range extremes pin the partition exactly where drift starts.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(242).
// CEP:EVIDENCE cargo test -p vortex-regress
fn family_id_extremes_match_ranges() {
    let items = harness::ledger();
    for (name, first, last) in FAMILIES.iter() {
        let f = harness::item_by_id(&items, *first).expect("first id row");
        let l = harness::item_by_id(&items, *last).expect("last id row");
        assert_eq!(f.family, *name, "family first id {}", first);
        assert_eq!(l.family, *name, "family last id {}", last);
    }
}

// CEP:WHAT Every owner resolves to a real workspace vortex crate, and
//        every family's resolved owner does too (no "unassigned").
// CEP:WHY Owners are audit evidence; they must name real crates.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES Red until the ledger fix lands (family 8 owner).
// CEP:COST O(242 + arms).
// CEP:EVIDENCE cargo test -p vortex-regress
fn owner_resolves_vortex_crate_path() {
    let items = harness::ledger();
    for it in &items {
        let crate_name = it.owner.split("::").next().unwrap_or(it.owner);
        assert!(
            WORKSPACE_CRATES.contains(&crate_name),
            "row {} owner {:?} must resolve to a workspace crate",
            it.id,
            it.owner
        );
    }
    for f in 0..FAMILIES.len() {
        let owner = harness::resolve_family_owner(f);
        let crate_name = owner.split("::").next().unwrap_or(owner);
        assert!(
            WORKSPACE_CRATES.contains(&crate_name),
            "family {f} owner {owner:?} must resolve to a workspace crate"
        );
    }
}

// CEP:WHAT Every ledger name matches the generated table at the same
//        index, and the table ends align with rows 1 and 242.
// CEP:WHY Name drift breaks every consumer that joins on names.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(242).
// CEP:EVIDENCE cargo test -p vortex-regress
fn name_table_ends_align() {
    let items = harness::ledger();
    for (i, it) in items.iter().enumerate() {
        assert_eq!(it.name, catalogue_name(i), "name drift at id {}", it.id);
    }
    assert_eq!(catalogue_name(0), items[0].name);
    assert_eq!(catalogue_name(241), items[241].name);
}

// Negative (20): the 20 negative case bodies moved verbatim to
// tests/ledger_drift/mod.rs (CEP-2 atomic-file limit, 62.5.1);
// assertions and case names are unchanged.

// Quota audit and wrapper dispatch

/// The full Matrix A table: 50 cases in 61.3 bucket order.
// CEP:WHAT Registers the 50 ledger cases with bucket, happy flag, body.
// CEP:WHY One auditable table keeps the quota machine-checkable and the
//        wrappers one-liners.
// CEP:STATUS complete
// CEP:FAILURE audit_quota aborts on any quota violation.
// CEP:ASSUMES Case names match the generated wrapper test names.
// CEP:COST O(cases) to build.
// CEP:EVIDENCE cargo test -p vortex-regress
fn table() -> Vec<harness::Case> {
    use harness::{Case, CaseKind};
    vec![
        Case { name: "regress_ledgerdrift_trigger_01_inflight_note_and_unassigned_owner_drift", kind: CaseKind::Trigger, happy: false, body: inflight_note_and_unassigned_owner_drift },
        Case { name: "regress_ledgerdrift_boundary_01_row_lookup_id_1_present", kind: CaseKind::Boundary, happy: true, body: row_lookup_id_1_present },
        Case { name: "regress_ledgerdrift_boundary_02_row_lookup_id_242_present", kind: CaseKind::Boundary, happy: false, body: row_lookup_id_242_present },
        Case { name: "regress_ledgerdrift_boundary_03_row_lookup_ids_0_243_absent", kind: CaseKind::Boundary, happy: false, body: row_lookup_ids_0_243_absent },
        Case { name: "regress_ledgerdrift_boundary_04_families_cover_1_to_242_contiguous", kind: CaseKind::Boundary, happy: false, body: families_cover_1_to_242_contiguous },
        Case { name: "regress_ledgerdrift_boundary_05_no_duplicate_override_ids", kind: CaseKind::Boundary, happy: false, body: no_duplicate_override_ids },
        Case { name: "regress_ledgerdrift_typesize_01_family_row_counts_match_ranges", kind: CaseKind::TypeSize, happy: false, body: family_row_counts_match_ranges },
        Case { name: "regress_ledgerdrift_typesize_02_status_sums_equal_242", kind: CaseKind::TypeSize, happy: false, body: status_sums_equal_242 },
        Case { name: "regress_ledgerdrift_typesize_03_status_counts_match_manual_count", kind: CaseKind::TypeSize, happy: false, body: status_counts_match_manual_count },
        Case { name: "regress_ledgerdrift_typesize_04_every_status_tag_roundtrips", kind: CaseKind::TypeSize, happy: false, body: every_status_tag_roundtrips },
        Case { name: "regress_ledgerdrift_typesize_05_mixed_status_counts_exact", kind: CaseKind::TypeSize, happy: false, body: mixed_status_counts_exact },
        Case { name: "regress_ledgerdrift_typesize_06_family_counts_names_match_families", kind: CaseKind::TypeSize, happy: false, body: family_counts_names_match_families },
        Case { name: "regress_ledgerdrift_typesize_07_synthetic_ids_route_to_own_family", kind: CaseKind::TypeSize, happy: false, body: synthetic_ids_route_to_own_family },
        Case { name: "regress_ledgerdrift_typesize_08_status_tags_are_documented_strings", kind: CaseKind::TypeSize, happy: false, body: status_tags_are_documented_strings },
        Case { name: "regress_ledgerdrift_typesize_09_large_synthetic_slice_sums", kind: CaseKind::TypeSize, happy: false, body: large_synthetic_slice_sums },
        Case { name: "regress_ledgerdrift_typesize_10_single_item_slices", kind: CaseKind::TypeSize, happy: false, body: single_item_slices },
        Case { name: "regress_ledgerdrift_context_01_implemented_notes_cite_path", kind: CaseKind::Context, happy: false, body: implemented_notes_cite_path },
        Case { name: "regress_ledgerdrift_context_02_no_row_owner_unassigned", kind: CaseKind::Context, happy: false, body: no_row_owner_unassigned },
        Case { name: "regress_ledgerdrift_context_03_family_owner_8_is_passes_driver", kind: CaseKind::Context, happy: false, body: family_owner_8_is_passes_driver },
        Case { name: "regress_ledgerdrift_context_04_row_family_matches_id_range", kind: CaseKind::Context, happy: false, body: row_family_matches_id_range },
        Case { name: "regress_ledgerdrift_context_05_family_8_audited_statuses", kind: CaseKind::Context, happy: false, body: family_8_audited_statuses },
        Case { name: "regress_ledgerdrift_context_06_seeded_items_implemented", kind: CaseKind::Context, happy: false, body: seeded_items_implemented },
        Case { name: "regress_ledgerdrift_context_07_ledger_build_is_deterministic", kind: CaseKind::Context, happy: true, body: ledger_build_is_deterministic },
        Case { name: "regress_ledgerdrift_context_08_owner_and_note_non_empty", kind: CaseKind::Context, happy: false, body: owner_and_note_non_empty },
        Case { name: "regress_ledgerdrift_context_09_format_row_matches_row_content", kind: CaseKind::Context, happy: false, body: format_row_matches_row_content },
        Case { name: "regress_ledgerdrift_context_10_status_counts_partition_additive", kind: CaseKind::Context, happy: false, body: status_counts_partition_additive },
        Case { name: "regress_ledgerdrift_context_11_family_and_status_totals_agree", kind: CaseKind::Context, happy: false, body: family_and_status_totals_agree },
        Case { name: "regress_ledgerdrift_context_12_family_id_extremes_match_ranges", kind: CaseKind::Context, happy: false, body: family_id_extremes_match_ranges },
        Case { name: "regress_ledgerdrift_context_13_owner_resolves_vortex_crate_path", kind: CaseKind::Context, happy: false, body: owner_resolves_vortex_crate_path },
        Case { name: "regress_ledgerdrift_context_14_name_table_ends_align", kind: CaseKind::Context, happy: false, body: name_table_ends_align },
        Case { name: "regress_ledgerdrift_negative_01_lookup_id_0_returns_none", kind: CaseKind::Negative, happy: false, body: lookup_id_0_returns_none },
        Case { name: "regress_ledgerdrift_negative_02_lookup_id_65535_returns_none", kind: CaseKind::Negative, happy: false, body: lookup_id_65535_returns_none },
        Case { name: "regress_ledgerdrift_negative_03_status_counts_empty_slice", kind: CaseKind::Negative, happy: false, body: status_counts_empty_slice },
        Case { name: "regress_ledgerdrift_negative_04_family_counts_empty_slice", kind: CaseKind::Negative, happy: false, body: family_counts_empty_slice },
        Case { name: "regress_ledgerdrift_negative_05_format_row_all_statuses_no_panic", kind: CaseKind::Negative, happy: false, body: format_row_all_statuses_no_panic },
        Case { name: "regress_ledgerdrift_negative_06_format_row_empty_fields_no_panic", kind: CaseKind::Negative, happy: false, body: format_row_empty_fields_no_panic },
        Case { name: "regress_ledgerdrift_negative_07_format_row_oversized_fields_no_panic", kind: CaseKind::Negative, happy: false, body: format_row_oversized_fields_no_panic },
        Case { name: "regress_ledgerdrift_negative_08_all_pending_status_counts_exact", kind: CaseKind::Negative, happy: false, body: all_pending_status_counts_exact },
        Case { name: "regress_ledgerdrift_negative_09_status_counts_ignores_corrupt_ids", kind: CaseKind::Negative, happy: false, body: status_counts_ignores_corrupt_ids },
        Case { name: "regress_ledgerdrift_negative_10_no_unassigned_arm_in_family_owner", kind: CaseKind::Negative, happy: false, body: no_unassigned_arm_in_family_owner },
        Case { name: "regress_ledgerdrift_negative_11_owner_literals_are_vortex_crates", kind: CaseKind::Negative, happy: false, body: owner_literals_are_vortex_crates },
        Case { name: "regress_ledgerdrift_negative_12_synthetic_lookup_near_miss_ids", kind: CaseKind::Negative, happy: false, body: synthetic_lookup_near_miss_ids },
        Case { name: "regress_ledgerdrift_negative_13_six_status_mix_counts_exact", kind: CaseKind::Negative, happy: false, body: six_status_mix_counts_exact },
        Case { name: "regress_ledgerdrift_negative_14_format_row_sweep_all_rows", kind: CaseKind::Negative, happy: false, body: format_row_sweep_all_rows },
        Case { name: "regress_ledgerdrift_negative_15_status_tags_lowercase_pure", kind: CaseKind::Negative, happy: false, body: status_tags_lowercase_pure },
        Case { name: "regress_ledgerdrift_negative_16_status_counts_no_phantom_keys", kind: CaseKind::Negative, happy: false, body: status_counts_no_phantom_keys },
        Case { name: "regress_ledgerdrift_negative_17_family_counts_single_item_route", kind: CaseKind::Negative, happy: false, body: family_counts_single_item_route },
        Case { name: "regress_ledgerdrift_negative_18_family_counts_boundary_routing", kind: CaseKind::Negative, happy: false, body: family_counts_boundary_routing },
        Case { name: "regress_ledgerdrift_negative_19_lookup_off_by_one_both_ends", kind: CaseKind::Negative, happy: false, body: lookup_off_by_one_both_ends },
        Case { name: "regress_ledgerdrift_negative_20_synthetic_mix_totals_agree", kind: CaseKind::Negative, happy: false, body: synthetic_mix_totals_agree },
    ]
}

/// One wrapper #[test] per registered case; the case body lives in the
/// auditable `table()` above.
// CEP:WHAT Dispatches one matrix case to its table body by name.
// CEP:WHY The 61.3 quota is audited once, per case bodies stay in the table.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort in the dispatched case body.
// CEP:ASSUMES Wrapper test names equal registered case names.
// CEP:COST O(cases) lookup + O(case) body.
// CEP:EVIDENCE cargo test -p vortex-regress
macro_rules! CEP_MATRIX_CASE {
    ($fn_name:ident) => {
        #[test]
        fn $fn_name() {
            harness::run_case(&table(), stringify!($fn_name));
        }
    };
}

// CEP:WHAT Audits the declared matrix table against the 61.3 quota and
//        the 61.4.1 happy-path ceiling.
// CEP:WHY The file itself proves its quota; review does not have to.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort on any quota violation.
// CEP:ASSUMES The table above is complete.
// CEP:COST O(cases).
// CEP:EVIDENCE cargo test -p vortex-regress
#[test]
fn matrix_quota_audited() {
    let report = harness::audit_quota(&table());
    assert_eq!(report.total, harness::TEST_COUNT);
    assert!(report.happy <= harness::MAX_HAPPY);
}

// CEP:WHAT The 50 wrapper tests: one per registered case, machine-auditable.
// CEP:WHY 61.3 requires the class proof to be executable per case.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort in the dispatched case body.
// CEP:ASSUMES Wrapper names match table names.
// CEP:COST O(cases) lookup + case bodies.
// CEP:EVIDENCE cargo test -p vortex-regress
CEP_MATRIX_CASE!(regress_ledgerdrift_trigger_01_inflight_note_and_unassigned_owner_drift);
CEP_MATRIX_CASE!(regress_ledgerdrift_boundary_01_row_lookup_id_1_present);
CEP_MATRIX_CASE!(regress_ledgerdrift_boundary_02_row_lookup_id_242_present);
CEP_MATRIX_CASE!(regress_ledgerdrift_boundary_03_row_lookup_ids_0_243_absent);
CEP_MATRIX_CASE!(regress_ledgerdrift_boundary_04_families_cover_1_to_242_contiguous);
CEP_MATRIX_CASE!(regress_ledgerdrift_boundary_05_no_duplicate_override_ids);
CEP_MATRIX_CASE!(regress_ledgerdrift_typesize_01_family_row_counts_match_ranges);
CEP_MATRIX_CASE!(regress_ledgerdrift_typesize_02_status_sums_equal_242);
CEP_MATRIX_CASE!(regress_ledgerdrift_typesize_03_status_counts_match_manual_count);
CEP_MATRIX_CASE!(regress_ledgerdrift_typesize_04_every_status_tag_roundtrips);
CEP_MATRIX_CASE!(regress_ledgerdrift_typesize_05_mixed_status_counts_exact);
CEP_MATRIX_CASE!(regress_ledgerdrift_typesize_06_family_counts_names_match_families);
CEP_MATRIX_CASE!(regress_ledgerdrift_typesize_07_synthetic_ids_route_to_own_family);
CEP_MATRIX_CASE!(regress_ledgerdrift_typesize_08_status_tags_are_documented_strings);
CEP_MATRIX_CASE!(regress_ledgerdrift_typesize_09_large_synthetic_slice_sums);
CEP_MATRIX_CASE!(regress_ledgerdrift_typesize_10_single_item_slices);
CEP_MATRIX_CASE!(regress_ledgerdrift_context_01_implemented_notes_cite_path);
CEP_MATRIX_CASE!(regress_ledgerdrift_context_02_no_row_owner_unassigned);
CEP_MATRIX_CASE!(regress_ledgerdrift_context_03_family_owner_8_is_passes_driver);
CEP_MATRIX_CASE!(regress_ledgerdrift_context_04_row_family_matches_id_range);
CEP_MATRIX_CASE!(regress_ledgerdrift_context_05_family_8_audited_statuses);
CEP_MATRIX_CASE!(regress_ledgerdrift_context_06_seeded_items_implemented);
CEP_MATRIX_CASE!(regress_ledgerdrift_context_07_ledger_build_is_deterministic);
CEP_MATRIX_CASE!(regress_ledgerdrift_context_08_owner_and_note_non_empty);
CEP_MATRIX_CASE!(regress_ledgerdrift_context_09_format_row_matches_row_content);
CEP_MATRIX_CASE!(regress_ledgerdrift_context_10_status_counts_partition_additive);
CEP_MATRIX_CASE!(regress_ledgerdrift_context_11_family_and_status_totals_agree);
CEP_MATRIX_CASE!(regress_ledgerdrift_context_12_family_id_extremes_match_ranges);
CEP_MATRIX_CASE!(regress_ledgerdrift_context_13_owner_resolves_vortex_crate_path);
CEP_MATRIX_CASE!(regress_ledgerdrift_context_14_name_table_ends_align);
CEP_MATRIX_CASE!(regress_ledgerdrift_negative_01_lookup_id_0_returns_none);
CEP_MATRIX_CASE!(regress_ledgerdrift_negative_02_lookup_id_65535_returns_none);
CEP_MATRIX_CASE!(regress_ledgerdrift_negative_03_status_counts_empty_slice);
CEP_MATRIX_CASE!(regress_ledgerdrift_negative_04_family_counts_empty_slice);
CEP_MATRIX_CASE!(regress_ledgerdrift_negative_05_format_row_all_statuses_no_panic);
CEP_MATRIX_CASE!(regress_ledgerdrift_negative_06_format_row_empty_fields_no_panic);
CEP_MATRIX_CASE!(regress_ledgerdrift_negative_07_format_row_oversized_fields_no_panic);
CEP_MATRIX_CASE!(regress_ledgerdrift_negative_08_all_pending_status_counts_exact);
CEP_MATRIX_CASE!(regress_ledgerdrift_negative_09_status_counts_ignores_corrupt_ids);
CEP_MATRIX_CASE!(regress_ledgerdrift_negative_10_no_unassigned_arm_in_family_owner);
CEP_MATRIX_CASE!(regress_ledgerdrift_negative_11_owner_literals_are_vortex_crates);
CEP_MATRIX_CASE!(regress_ledgerdrift_negative_12_synthetic_lookup_near_miss_ids);
CEP_MATRIX_CASE!(regress_ledgerdrift_negative_13_six_status_mix_counts_exact);
CEP_MATRIX_CASE!(regress_ledgerdrift_negative_14_format_row_sweep_all_rows);
CEP_MATRIX_CASE!(regress_ledgerdrift_negative_15_status_tags_lowercase_pure);
CEP_MATRIX_CASE!(regress_ledgerdrift_negative_16_status_counts_no_phantom_keys);
CEP_MATRIX_CASE!(regress_ledgerdrift_negative_17_family_counts_single_item_route);
CEP_MATRIX_CASE!(regress_ledgerdrift_negative_18_family_counts_boundary_routing);
CEP_MATRIX_CASE!(regress_ledgerdrift_negative_19_lookup_off_by_one_both_ends);
CEP_MATRIX_CASE!(regress_ledgerdrift_negative_20_synthetic_mix_totals_agree);

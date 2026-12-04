// CEP:FILE crates/vortex-regress/tests/ledger_drift/mod.rs
// CEP:WHAT Matrix A (BUG-1 ledger drift) negative-bucket bodies: the 20
//        negative case functions dispatched by the audited table() in
//        tests/ledger_matrix.rs (included there via `mod ledger_drift;`).
//        Bodies are moved verbatim with their full CEP blocks to keep
//        tests/ledger_matrix.rs inside the CEP-2 atomic-file limit
//        (62.5.1); no assertion is changed.
// CEP:WHY 62.5.3 file topology: a 50-case matrix with full per-case CEP
//        comment discipline exceeds one CEP-2 file; the case table and
//        the wrapper tail stay with the matrix so the quota audit remains
//        machine-checkable, and the body home is one mod hop away.
// CEP:CLASS CEP-2 (Test Harness)
// CEP:STATUS complete
// CEP:FAILURE Assertion abort in a dispatched case body, exactly as
//        before the move (only the file boundary changed).
// CEP:ASSUMES Case function names match the registered names in the
//        matrix table; every function here is referenced by that table().
// CEP:COST O(242) per ledger build; identical to the pre-split cost.
// CEP:EVIDENCE cargo test -p vortex-regress
//! Negative-bucket case bodies for the BUG-1 ledger-drift matrix.

use std::collections::BTreeSet;

use vortex_passes_driver::{FAMILIES, Item, Status};

use vortex_regress::harness;

// Negative (20)

// CEP:WHAT Id 0 lookups return nothing without panicking.
// CEP:WHY Off-by-one below the table must not alias row 1.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(242).
// CEP:EVIDENCE cargo test -p vortex-regress
pub(crate) fn lookup_id_0_returns_none() {
    let items = harness::ledger();
    assert!(harness::item_by_id(&items, 0).is_none());
}

// CEP:WHAT Id 65535 (u16::MAX) lookups return nothing without panicking.
// CEP:WHY The maximum id must not wrap onto a real row.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(242).
// CEP:EVIDENCE cargo test -p vortex-regress
pub(crate) fn lookup_id_65535_returns_none() {
    let items = harness::ledger();
    assert!(harness::item_by_id(&items, u16::MAX).is_none());
}

// CEP:WHAT status_counts over an empty slice yields an empty map.
// CEP:WHY Empty input is the smallest aggregate boundary.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-regress
pub(crate) fn status_counts_empty_slice() {
    let empty: Vec<Item> = Vec::new();
    assert!(harness::status_counts(&empty).is_empty());
}

// CEP:WHAT family_counts over an empty slice yields the nine family
//        slots, each empty, with zero total.
// CEP:WHY Empty input must not fabricate per-family counts.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-regress
pub(crate) fn family_counts_empty_slice() {
    let empty: Vec<Item> = Vec::new();
    let fam = harness::family_counts(&empty);
    assert_eq!(fam.len(), FAMILIES.len());
    assert!(fam.iter().all(|(_, c)| c.is_empty()));
}

// CEP:WHAT format_row renders a synthetic row for each of the six
//        statuses without panicking, keeping the tag visible.
// CEP:WHY Every status must survive the CLI formatter.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(tags).
// CEP:EVIDENCE cargo test -p vortex-regress
pub(crate) fn format_row_all_statuses_no_panic() {
    for status in harness::all_statuses() {
        let item = harness::synthetic_item(7, status);
        let row = harness::format_row(&item);
        assert!(!row.is_empty());
        assert!(row.contains(status.tag()));
    }
}

// CEP:WHAT format_row survives rows with empty string fields.
// CEP:WHY Degenerate rows must not break the table renderer.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(row).
// CEP:EVIDENCE cargo test -p vortex-regress
pub(crate) fn format_row_empty_fields_no_panic() {
    let item = Item {
        id: 5,
        name: "",
        family: "",
        owner: "",
        status: Status::Pending,
        note: "",
    };
    let row = harness::format_row(&item);
    assert!(row.contains("pending"));
    assert!(row.trim_start().starts_with('5'));
}

// CEP:WHAT format_row survives rows with oversized (200-char) fields.
// CEP:WHY Widths are minimums; long fields must extend, not panic.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(row).
// CEP:EVIDENCE cargo test -p vortex-regress
pub(crate) fn format_row_oversized_fields_no_panic() {
    const LONG: &str = "regress_padding_padding_padding_padding_padding_padding_padding_padding_padding_padding_padding_padding_padding_padding_padding_padding";
    let item = Item {
        id: u16::MAX,
        name: LONG,
        family: LONG,
        owner: LONG,
        status: Status::Analysis,
        note: LONG,
    };
    let row = harness::format_row(&item);
    assert!(row.contains(LONG));
    assert!(row.contains("analysis"));
}

// CEP:WHAT A five-row all-Pending slice aggregates to exactly
//        {"pending": 5}.
// CEP:WHY Single-status slices must not leak phantom keys.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(slice).
// CEP:EVIDENCE cargo test -p vortex-regress
pub(crate) fn all_pending_status_counts_exact() {
    let items: Vec<Item> = (1..=5)
        .map(|i| harness::synthetic_item(i, Status::Pending))
        .collect();
    let counts = harness::status_counts(&items);
    assert_eq!(counts.len(), 1);
    assert_eq!(counts.get("pending"), Some(&5));
}

// CEP:WHAT status_counts ignores corrupt row ids (0 and 65535) because
//        it aggregates by tag only, without panicking.
// CEP:WHY Corrupt ids must not corrupt the status aggregate.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(slice).
// CEP:EVIDENCE cargo test -p vortex-regress
pub(crate) fn status_counts_ignores_corrupt_ids() {
    let items = vec![
        harness::synthetic_item(0, Status::Implemented),
        harness::synthetic_item(u16::MAX, Status::Pending),
    ];
    let counts = harness::status_counts(&items);
    assert_eq!(counts.get("implemented"), Some(&1));
    assert_eq!(counts.get("pending"), Some(&1));
    assert_eq!(counts.values().sum::<usize>(), 2);
}

// CEP:WHAT The family_owner source carries no "unassigned" arm.
// CEP:WHY BUG-1's source-level drift: the fallback arm is the root of
//        the unassigned owner.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES Red until the ledger fix lands.
// CEP:COST O(source).
// CEP:EVIDENCE cargo test -p vortex-regress
pub(crate) fn no_unassigned_arm_in_family_owner() {
    assert!(
        !harness::family_owner_body().contains("unassigned"),
        "family_owner still carries the unassigned fallback arm"
    );
}

// CEP:WHAT Every owner literal inside family_owner names a vortex crate.
// CEP:WHY Fallback owners are real crates or the drift returns.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES Red until the ledger fix lands ("unassigned" literal).
// CEP:COST O(literals).
// CEP:EVIDENCE cargo test -p vortex-regress
pub(crate) fn owner_literals_are_vortex_crates() {
    let literals = harness::family_owner_literals();
    assert!(!literals.is_empty(), "no owner literals parsed");
    for literal in literals {
        assert!(
            literal.starts_with("vortex-"),
            "owner literal {literal:?} must be a vortex crate"
        );
    }
}

// CEP:WHAT Near-miss lookups just past both table ends (243, 0) miss
//        while the adjacent real rows (241, 2) hit.
// CEP:WHY Boundary contrast proves the range, not the lookup.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(242).
// CEP:EVIDENCE cargo test -p vortex-regress
pub(crate) fn synthetic_lookup_near_miss_ids() {
    let items = harness::ledger();
    assert!(harness::item_by_id(&items, 243).is_none(), "just past the end");
    assert!(harness::item_by_id(&items, 241).is_some(), "just inside the end");
    assert!(harness::item_by_id(&items, 0).is_none(), "just before the start");
    assert!(harness::item_by_id(&items, 2).is_some(), "just inside the start");
}

// CEP:WHAT One row per status aggregates to six keys of exactly 1.
// CEP:WHY The full status alphabet must coexist in one aggregate.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(tags).
// CEP:EVIDENCE cargo test -p vortex-regress
pub(crate) fn six_status_mix_counts_exact() {
    let statuses = harness::all_statuses();
    let items: Vec<Item> = statuses
        .iter()
        .enumerate()
        .map(|(i, s)| harness::synthetic_item((i + 1) as u16, *s))
        .collect();
    let counts = harness::status_counts(&items);
    assert_eq!(counts.len(), 6);
    for s in statuses {
        assert_eq!(counts.get(s.tag()), Some(&1));
    }
}

// CEP:WHAT format_row sweeps all 242 ledger rows without panicking and
//        keeps every id readable.
// CEP:WHY The full-table render is the CLI's real workload.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(242 * row).
// CEP:EVIDENCE cargo test -p vortex-regress
pub(crate) fn format_row_sweep_all_rows() {
    let items = harness::ledger();
    for it in &items {
        let row = harness::format_row(it);
        assert!(!row.is_empty());
        assert!(
            row.trim_start().starts_with(&it.id.to_string()),
            "row {} id unreadable",
            it.id
        );
    }
}

// CEP:WHAT Status tags are pure lowercase ASCII plus '-', anchored.
// CEP:WHY Tags are sort keys; stray characters would reorder reports.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(tags).
// CEP:EVIDENCE cargo test -p vortex-regress
pub(crate) fn status_tags_lowercase_pure() {
    for status in harness::all_statuses() {
        let tag = status.tag();
        assert!(!tag.is_empty());
        assert!(
            tag.chars().all(|c| c.is_ascii_lowercase() || c == '-'),
            "tag {tag} must be lowercase ASCII"
        );
        assert!(!tag.starts_with('-') && !tag.ends_with('-'), "tag {tag}");
    }
}

// CEP:WHAT The ledger aggregate exposes no key outside the six
//        documented tags, and a single-status slice has exactly one key.
// CEP:WHY Phantom keys would silently inflate coverage numbers.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(242).
// CEP:EVIDENCE cargo test -p vortex-regress
pub(crate) fn status_counts_no_phantom_keys() {
    let documented: BTreeSet<&str> = harness::all_statuses().iter().map(|s| s.tag()).collect();
    let items = harness::ledger();
    for tag in harness::status_counts(&items).keys() {
        assert!(documented.contains(tag), "phantom tag {tag}");
    }
    let one = vec![harness::synthetic_item(9, Status::ModelDelegated)];
    let single = harness::status_counts(&one);
    assert_eq!(single.len(), 1);
    assert!(single.contains_key("model-delegated"));
}

// CEP:WHAT A single synthetic row (id 100) routes to the Loop family
//        only; the other eight stay empty.
// CEP:WHY Single-item routing is the smallest family_counts case.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(9).
// CEP:EVIDENCE cargo test -p vortex-regress
pub(crate) fn family_counts_single_item_route() {
    let items = vec![harness::synthetic_item(100, Status::Pending)];
    let fam = harness::family_counts(&items);
    for (fi, (_, c)) in fam.iter().enumerate() {
        if fi == 3 {
            assert_eq!(c.get("pending"), Some(&1), "id 100 routes to Loop Transformations");
            assert_eq!(c.len(), 1);
        } else {
            assert!(c.is_empty(), "family {fi} must stay empty");
        }
    }
}

// CEP:WHAT Boundary ids 242 and 1 route to their families and never to
//        any other family slot.
// CEP:WHY The complement of the routing check: no misrouting at the
//        extremes.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(2 * 9).
// CEP:EVIDENCE cargo test -p vortex-regress
pub(crate) fn family_counts_boundary_routing() {
    for (id, idx) in [(242u16, 8usize), (1u16, 0usize)] {
        let items = vec![harness::synthetic_item(id, Status::Analysis)];
        let fam = harness::family_counts(&items);
        for (fi, (_, c)) in fam.iter().enumerate() {
            if fi == idx {
                assert_eq!(c.get("analysis"), Some(&1), "id {id} routes to family {idx}");
                assert_eq!(c.len(), 1);
            } else {
                assert!(c.is_empty(), "id {id} must not route to family {fi}");
            }
        }
    }
}

// CEP:WHAT Lookups at 0/1/242/243 hit exactly the inside rows.
// CEP:WHY Off-by-one at both ends is the classic ledger drift.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(242).
// CEP:EVIDENCE cargo test -p vortex-regress
pub(crate) fn lookup_off_by_one_both_ends() {
    let items = harness::ledger();
    assert!(harness::item_by_id(&items, 0).is_none());
    assert!(harness::item_by_id(&items, 1).is_some());
    assert!(harness::item_by_id(&items, 242).is_some());
    assert!(harness::item_by_id(&items, 243).is_none());
}

// CEP:WHAT A synthetic mix across families and statuses makes the family
//        and status totals agree at the slice length.
// CEP:WHY Mixed routing must not double-count or drop rows.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(9 + tags).
// CEP:EVIDENCE cargo test -p vortex-regress
pub(crate) fn synthetic_mix_totals_agree() {
    let items = vec![
        harness::synthetic_item(50, Status::Implemented),
        harness::synthetic_item(100, Status::Pending),
        harness::synthetic_item(160, Status::Partial),
    ];
    let fam = harness::family_counts(&items);
    assert_eq!(
        fam.iter().map(|(_, c)| c.values().sum::<usize>()).sum::<usize>(),
        3
    );
    assert_eq!(harness::status_counts(&items).values().sum::<usize>(), 3);
    assert_eq!(fam[1].1.values().sum::<usize>(), 1, "id 50 routes to family 1");
    assert_eq!(fam[3].1.values().sum::<usize>(), 1, "id 100 routes to family 3");
    assert_eq!(fam[5].1.values().sum::<usize>(), 1, "id 160 routes to family 5");
}

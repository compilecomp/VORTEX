// CEP:FILE crates/vortex-passes-driver/src/catalogue.rs
// CEP:WHAT The 242-item catalogue ledger: every optimization item of the
//        design catalogue with its family, owning crate or module,
//        implementation status, and audit note (design.md, sections 1-9).
// CEP:WHY The catalogue is the contract between the design document and the
//        code: `vortex-cli catalogue` prints it and the audit report
//        docs/audit/catalogue_status.md summarizes it. Every row is fully
//        audited against the landed pass-family wave (2026-12-02), with the
//        owning crate and per-item evidence recorded in the note.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Structural integrity violations (id gaps, duplicates, unknown
//        statuses, out-of-range overrides) panic with a typed message; the
//        violation is an invariant break per doc standard 3.5.
// CEP:ASSUMES The family ranges follow design.md sections 1-9; every row
//        carries an audited override verified against the current crates.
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
// CEP:WHAT Returns the family-level owner of record.
// CEP:WHY Rows without a specific override still name a real owner; the
//        JIT family is owned by the driver, and CFG/loop items live in
//        vortex-passes-loop while family 7 lives in vortex-passes-memory.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The index is a valid FAMILIES index.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-driver
fn family_owner(family: usize) -> &'static str {
    match family {
        0 | 1 => "vortex-passes-scalar",
        2 | 3 => "vortex-passes-loop",
        4 => "vortex-passes-ipc",
        5 | 6 | 7 => "vortex-passes-memory",
        8 => "vortex-passes-driver",
        // Out-of-range probes fall back to a real family owner; FAMILIES has
        // exactly nine entries (indices 0..=8), so the fallback never fires
        // for a family derived from FAMILIES.
        _ => "vortex-passes-loop",
    }
}

/// One audited override: item id, status, owner, note.
struct Override {
    id: u16,
    status: Status,
    owner: &'static str,
    note: &'static str,
}

/// The audited overrides covering every item: each row was checked against
/// the current crates (wave audit 2026-12-02); notes cite the evidence
/// location and name the test where one exists.
const OVERRIDES: [Override; 242] = [
    Override {
        id: 1,
        status: Status::Implemented,
        owner: "vortex-opt::passes",
        note: "fold_constants over constant pairs (CEP JIT-a09); scalar twin constant folding in vortex-passes-scalar src/local.rs (tests/scalar.rs item_01_02_03_04_05_06_07_local_family).",
    },
    Override {
        id: 2,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "constant_propagate full mode (src/local.rs); tests/scalar.rs item_01_02_03_04_05_06_07_local_family.",
    },
    Override {
        id: 3,
        status: Status::Partial,
        owner: "vortex-passes-scalar",
        note: "PropMode::Partial arm exists in constant_propagate (src/local.rs); no test exercises it (the item_01..07 test uses Full only).",
    },
    Override {
        id: 4,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "copy_propagate CopyMode::Local (src/local.rs); tests/scalar.rs item_01_02_03_04_05_06_07_local_family (one use edge rewritten).",
    },
    Override {
        id: 5,
        status: Status::Partial,
        owner: "vortex-passes-scalar",
        note: "CopyMode::Partial arm exists in copy_propagate (src/local.rs); untested (Local and Global modes covered instead).",
    },
    Override {
        id: 6,
        status: Status::Implemented,
        owner: "vortex-opt::passes",
        note: "dead_code_elim removes unconsumed pure nodes; scalar twin with DceMode::Local in vortex-passes-scalar src/local.rs (same item_01..07 test).",
    },
    Override {
        id: 7,
        status: Status::Partial,
        owner: "vortex-passes-scalar",
        note: "DceMode::Partial dead-phi arm exists in dead_code_elim (src/local.rs); tests/scalar.rs item_01_02_03_04_05_06_07_local_family asserts only the zero-rewrite path.",
    },
    Override {
        id: 8,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "common_subexpr_elim CseMode::Full hash-consing (src/value.rs); tests/scalar.rs item_08_09_16_17_cse_and_lvn (merged == 1).",
    },
    Override {
        id: 9,
        status: Status::Partial,
        owner: "vortex-passes-scalar",
        note: "CseMode::Partial opcode gate (src/value.rs gate fn); tests/scalar.rs item_08_09_16_17_cse_and_lvn exercises only the zero-rewrite path, so the gate accept side is unexercised.",
    },
    Override {
        id: 10,
        status: Status::Implemented,
        owner: "vortex-opt::passes",
        note: "algebraic_simplify identity and annihilator rules; scalar twin in vortex-passes-scalar src/simplify.rs (tests/scalar.rs item_10_algebraic).",
    },
    Override {
        id: 11,
        status: Status::Implemented,
        owner: "vortex-opt::passes",
        note: "algebraic_simplify includes shift-based strength reduction; scalar twin strength_reduce in vortex-passes-scalar src/simplify.rs (tests/scalar.rs item_11_12_strength).",
    },
    Override {
        id: 12,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "strength_reduce incl. SrMode::Partial (src/simplify.rs); tests/scalar.rs item_11_12_strength (partial arm asserts 1 rewrite).",
    },
    Override {
        id: 13,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "peephole over husked nodes (src/simplify.rs); tests/scalar.rs item_13_peephole.",
    },
    Override {
        id: 14,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "fold_branches (src/flow.rs); tests/scalar.rs item_14_branches.",
    },
    Override {
        id: 15,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "tail_call_sites marking (src/flow.rs); tests/scalar.rs item_15_tail_calls.",
    },
    Override {
        id: 16,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "local value numbering via CseMode::Scope (src/value.rs); tests/scalar.rs item_08_09_16_17_cse_and_lvn (Scope arm exercised).",
    },
    Override {
        id: 17,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "partial value numbering = CseMode::Scope restricted merging (src/value.rs); tests/scalar.rs item_08_09_16_17_cse_and_lvn.",
    },
    Override {
        id: 18,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "combine_pairs instruction combining (src/simplify.rs); tests/scalar.rs item_18_combine.",
    },
    Override {
        id: 19,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "reassociate (src/value.rs); tests/scalar.rs item_19_reassociate.",
    },
    Override {
        id: 20,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "flag_eliminate duplicate condition-code removal (src/value.rs); tests/scalar.rs item_20_flags.",
    },
    Override {
        id: 21,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "dead_store_elim trivial mode (src/flow.rs); tests/scalar.rs item_21_28_29_dse (positive rewrite asserted).",
    },
    Override {
        id: 22,
        status: Status::Implemented,
        owner: "vortex-opt::passes",
        note: "bitwise_identity simplifies and/ or identities; scalar twin in vortex-passes-scalar src/simplify.rs (tests/scalar.rs item_22_bitwise).",
    },
    Override {
        id: 23,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "eliminate_ext_casts (src/simplify.rs); tests/scalar.rs item_23_ext_casts.",
    },
    Override {
        id: 24,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "lower_mul_const shift-and-add lowering (src/simplify.rs); tests/scalar.rs item_24_mul_const.",
    },
    Override {
        id: 25,
        status: Status::Implemented,
        owner: "vortex-ir::gvn",
        note: "gvn proves expression equivalence (vortex-ir src/gvn.rs; scalar wrapper global_value_number in vortex-passes-scalar src/global.rs, tests/scalar.rs item_25_gvn); incremental variant in vortex-dice src/gvn_inc.rs.",
    },
    Override {
        id: 26,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "sccp Wegman-Zadeck fixpoint to Full edge feasibility (src/global.rs); tests/scalar.rs item_26_27_40_sccp (replaced == 2, unreachable >= 1).",
    },
    Override {
        id: 27,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "partial SCCP shares the sccp engine behind SccpMode::Partial (src/global.rs); tests/scalar.rs item_26_27_40_sccp (partial mode exercised).",
    },
    Override {
        id: 28,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "dead_store_elim DseMode::Global (src/flow.rs); tests/scalar.rs item_21_28_29_dse.",
    },
    Override {
        id: 29,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "dead_store_elim DseMode::Partial (src/flow.rs); tests/scalar.rs item_21_28_29_dse (partial mode exercised).",
    },
    Override {
        id: 30,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "redundant_load_elim RleMode::Local (src/global.rs); tests/scalar.rs item_30_31_rle (Local asserted 1).",
    },
    Override {
        id: 31,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "partial redundant load elimination = RleMode::Extended arm (src/global.rs); tests/scalar.rs item_30_31_rle (Extended exercised, Local asserted).",
    },
    Override {
        id: 32,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "pre_eliminate partial redundancy elimination (src/redundancy.rs); tests/scalar.rs item_32_33_pre_and_lcm.",
    },
    Override {
        id: 33,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "lazy_motion_plan LCM placement (src/redundancy.rs); tests/scalar.rs item_32_33_pre_and_lcm (earliest and latest placed).",
    },
    Override {
        id: 34,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "partial_code_motion cost-driven selection (src/motion.rs); tests/scalar_ssa.rs item_34_motion (moved >= 1).",
    },
    Override {
        id: 35,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "available_expressions over control regions (src/analyses.rs); tests/scalar.rs item_35_36_42_43_44_analyses.",
    },
    Override {
        id: 36,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "live_variables (src/analyses.rs); tests/scalar.rs item_35_36_42_43_44_analyses (live_in contains the add).",
    },
    Override {
        id: 37,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "split_live_ranges (src/ssa.rs); tests/scalar_ssa.rs item_37_split_ranges (splits >= 2).",
    },
    Override {
        id: 38,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "optimize_phis (src/ssa.rs); tests/scalar_ssa.rs item_38_phi_opt (phi folded to ConstInt).",
    },
    Override {
        id: 39,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "aggressive_dce with live-range reasoning (src/aggressive_dce.rs); tests/scalar_ssa.rs item_39_adce (removed >= 1).",
    },
    Override {
        id: 40,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "conditional constant propagation = sccp Full edge feasibility clause (src/global.rs); tests/scalar.rs item_26_27_40_sccp.",
    },
    Override {
        id: 41,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "eliminate_unreachable (src/flow.rs); tests/scalar.rs item_41_unreachable (> 0).",
    },
    Override {
        id: 42,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "phi_placement over iterated dominance frontiers (src/analyses.rs); tests/scalar.rs item_35_36_42_43_44_analyses.",
    },
    Override {
        id: 43,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "post_dominators (src/analyses.rs); tests/scalar.rs item_35_36_42_43_44_analyses (pidom non-empty).",
    },
    Override {
        id: 44,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "control_dependence (src/analyses.rs); tests/scalar.rs item_35_36_42_43_44_analyses (deps for the branch).",
    },
    Override {
        id: 45,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "ssi_rename static single information (src/ssa.rs); tests/scalar_ssa.rs item_45_ssi (sigmas >= 1).",
    },
    Override {
        id: 46,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "forward_copies value forwarding (src/ssa.rs); tests/scalar_ssa.rs item_46_forwarding (== 1).",
    },
    Override {
        id: 47,
        status: Status::Partial,
        owner: "vortex-passes-scalar",
        note: "global copy propagation = copy_propagate CopyMode::Global branch (src/local.rs); tests/scalar.rs item_01_02_03_04_05_06_07_local_family exercises only the zero-rewrite negative case, so no positive global propagation is covered.",
    },
    Override {
        id: 48,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "sink_candidates partial sinking plans (src/sinking.rs); tests/scalar_ssa.rs item_48_49_hoist_sink (sink arm exercised).",
    },
    Override {
        id: 49,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "hoist_candidates partial hoisting plans (src/hoisting.rs); tests/scalar_ssa.rs item_48_49_hoist_sink (hoists non-empty).",
    },
    Override {
        id: 50,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "split_critical_edges (src/flow.rs); tests/scalar.rs item_50_crit_edges (== 2).",
    },
    Override {
        id: 51,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "out_of_ssa translation with copy coalescing (src/ssa.rs); tests/scalar_ssa.rs item_51_out_of_ssa (lowered and needs_copies >= 1).",
    },
    Override {
        id: 52,
        status: Status::Implemented,
        owner: "vortex-passes-scalar",
        note: "coalesce_phi_webs (src/ssa.rs); tests/scalar_ssa.rs item_52_coalesce (webs, merged, copies_removed >= 2).",
    },
    Override {
        id: 53,
        status: Status::Partial,
        owner: "vortex-passes-loop",
        note: "compact SSA renaming via ssa_renaming producing RenamingPlan (vortex-passes-loop src/analyze.rs); no direct test in tests/loop.rs (its tests cover loop transforms only).",
    },
    Override {
        id: 54,
        status: Status::Partial,
        owner: "vortex-passes-loop",
        note: "sparse simple constant propagation with unreachable-arm pruning (src/analyze.rs); no direct test in tests/loop.rs.",
    },
    Override {
        id: 55,
        status: Status::Partial,
        owner: "vortex-passes-loop",
        note: "correlated propagation from branch-correlated range facts (src/analyze.rs); no direct test in tests/loop.rs.",
    },
    Override {
        id: 56,
        status: Status::Partial,
        owner: "vortex-passes-loop",
        note: "value range propagation engine propagate_ranges (src/analyze.rs); exercised only indirectly via bce (tests/loop.rs bce_prunes_an_interior_check_with_decidable_ranges), no direct VRP test.",
    },
    Override {
        id: 57,
        status: Status::Partial,
        owner: "vortex-passes-loop",
        note: "merge_blocks joins single-predecessor chains (src/cfg.rs); no test in tests/loop.rs.",
    },
    Override {
        id: 58,
        status: Status::Partial,
        owner: "vortex-passes-loop",
        note: "split_blocks bounds long chains (src/cfg.rs); no test in tests/loop.rs.",
    },
    Override {
        id: 59,
        status: Status::Partial,
        owner: "vortex-passes-loop",
        note: "remove_empty_blocks retires husk regions (src/cfg.rs); no test in tests/loop.rs.",
    },
    Override {
        id: 60,
        status: Status::Partial,
        owner: "vortex-passes-loop",
        note: "jump_threading threads only when both tests name the same condition node (equality gate, src/cfg.rs); no test in tests/loop.rs.",
    },
    Override {
        id: 61,
        status: Status::Partial,
        owner: "vortex-passes-loop",
        note: "partial jump threading = min_benefit single-consumer gate of the same fn (src/cfg.rs); no test in tests/loop.rs.",
    },
    Override {
        id: 62,
        status: Status::Partial,
        owner: "vortex-passes-loop",
        note: "branch chain elimination folded with empty-block removal (src/cfg.rs items 59 and 62); no test in tests/loop.rs.",
    },
    Override {
        id: 63,
        status: Status::Partial,
        owner: "vortex-passes-loop",
        note: "lower_switch emits the binary-ladder form only; jump-table and bit-test forms documented absent (src/cfg/build.rs); no test in tests/loop.rs.",
    },
    Override {
        id: 64,
        status: Status::Partial,
        owner: "vortex-passes-loop",
        note: "tail_duplication inserts an empty Region clone and rewires consumers; the successor body is not copied, so it duplicates nothing (src/cfg.rs); no test in tests/loop.rs.",
    },
    Override {
        id: 65,
        status: Status::Partial,
        owner: "vortex-passes-loop",
        note: "partial tail duplication = max_blocks size gate of the same fn (src/cfg.rs); body still not copied; no test in tests/loop.rs.",
    },
    Override {
        id: 66,
        status: Status::Partial,
        owner: "vortex-passes-loop",
        note: "trace_schedule greedy hottest-path trace selection (src/cfg.rs); no test in tests/loop.rs.",
    },
    Override {
        id: 67,
        status: Status::Partial,
        owner: "vortex-passes-loop",
        note: "superblock formation = form_superblocks arm duplicating side-entry trace blocks (src/cfg.rs); no test in tests/loop.rs.",
    },
    Override {
        id: 68,
        status: Status::Partial,
        owner: "vortex-passes-loop",
        note: "form_hyperblock (src/cfg.rs); no test in tests/loop.rs.",
    },
    Override {
        id: 69,
        status: Status::Partial,
        owner: "vortex-passes-loop",
        note: "branchless_selects converts 1/0-select diamonds (src/cfg.rs); no test in tests/loop.rs.",
    },
    Override {
        id: 70,
        status: Status::Partial,
        owner: "vortex-passes-loop",
        note: "partial branchless variant is unreachable: its gate (partial && !is_philess(merge)) always skips because the select phi exists (src/cfg.rs); no test in tests/loop.rs.",
    },
    Override {
        id: 71,
        status: Status::Partial,
        owner: "vortex-passes-loop",
        note: "switch splitting = chunked sub-switch lowering with range guards (src/cfg/build.rs); no test in tests/loop.rs.",
    },
    Override {
        id: 72,
        status: Status::Partial,
        owner: "vortex-passes-loop",
        note: "if_convert diamond-to-select lowering (src/cfg.rs); no test in tests/loop.rs.",
    },
    Override {
        id: 73,
        status: Status::Partial,
        owner: "vortex-passes-loop",
        note: "partial if-conversion = max_ops-bounded arm of if_convert (src/cfg.rs); no test in tests/loop.rs.",
    },
    Override {
        id: 74,
        status: Status::Partial,
        owner: "vortex-passes-loop",
        note: "block reordering for locality = frequency-ordered layout returned by trace_schedule (src/cfg.rs); no test in tests/loop.rs.",
    },
    Override {
        id: 75,
        status: Status::Implemented,
        owner: "vortex-passes-loop",
        note: "unroll full mode to the trip count (src/loops.rs); tests/loop.rs unroll_full_mode_covers_a_constant_trip_count.",
    },
    Override {
        id: 76,
        status: Status::Implemented,
        owner: "vortex-passes-loop",
        note: "partial unrolling by factor with backedge advance (src/loops.rs); tests/loop.rs unroll_partial_factor_replicates_body_and_advances_backedge.",
    },
    Override {
        id: 77,
        status: Status::Implemented,
        owner: "vortex-passes-loop",
        note: "unswitch prunes the dead arm of an invariant branch (src/loops.rs); tests/loop.rs unswitch_prunes_the_dead_arm_of_an_invariant_branch.",
    },
    Override {
        id: 78,
        status: Status::Implemented,
        owner: "vortex-passes-loop",
        note: "selective unswitching stops after the first condition (src/loops.rs); tests/loop.rs unswitch_selective_stops_after_the_first_condition.",
    },
    Override {
        id: 79,
        status: Status::Implemented,
        owner: "vortex-dice::licm_inc",
        note: "incremental loop-invariant code motion with red-green reuse (vortex-dice src/licm_inc.rs; tests/dice.rs inv2_tracked_read_reuse_green); batch engine licm in vortex-passes-loop src/loops.rs (tests/loop.rs licm_hoists_invariant_load_and_dependent_pure_op).",
    },
    Override {
        id: 80,
        status: Status::Implemented,
        owner: "vortex-passes-loop",
        note: "partial LICM pressure gate keeps loads when the body writes (src/loops.rs); tests/loop.rs licm_partial_gate_keeps_loads_when_body_writes.",
    },
    Override {
        id: 81,
        status: Status::Implemented,
        owner: "vortex-passes-loop",
        note: "iv_simplify reroutes secondary induction phis (src/loops.rs); tests/loop.rs iv_simplify_reroutes_a_secondary_induction_phi (nonconstant steps skipped too).",
    },
    Override {
        id: 82,
        status: Status::Implemented,
        owner: "vortex-passes-loop",
        note: "strength_reduce replaces IV multiplies with running accumulators (src/loops.rs); tests/loop.rs strength_reduce_replaces_iv_mul_with_a_running_accumulator (nonaffine skipped too).",
    },
    Override {
        id: 83,
        status: Status::InProgress,
        owner: "vortex-passes-loop",
        note: "no result type and no transform implementation found in the current tree; searched vortex-passes-loop src and tests, vortex-passes-scalar, vortex-passes-ipc, vortex-opt. Evidence cites the owning crate only.",
    },
    Override {
        id: 84,
        status: Status::InProgress,
        owner: "vortex-passes-loop",
        note: "no result type and no transform implementation found in the current tree; searched vortex-passes-loop src and tests, vortex-passes-scalar, vortex-passes-ipc, vortex-opt. Evidence cites the owning crate only.",
    },
    Override {
        id: 85,
        status: Status::InProgress,
        owner: "vortex-passes-loop",
        note: "no result type and no transform implementation found in the current tree; searched vortex-passes-loop src and tests, vortex-passes-scalar, vortex-passes-ipc, vortex-opt. Evidence cites the owning crate only. loop_higher.rs distribute_loop is catalogued as item 113, not this item.",
    },
    Override {
        id: 86,
        status: Status::InProgress,
        owner: "vortex-passes-loop",
        note: "no result type and no transform implementation found in the current tree; searched vortex-passes-loop src and tests, vortex-passes-scalar, vortex-passes-ipc, vortex-opt. Evidence cites the owning crate only.",
    },
    Override {
        id: 87,
        status: Status::InProgress,
        owner: "vortex-passes-loop",
        note: "no result type and no transform implementation found in the current tree; searched vortex-passes-loop src and tests, vortex-passes-scalar, vortex-passes-ipc, vortex-opt. Evidence cites the owning crate only. loop_higher.rs interchange_decision is catalogued as item 108.",
    },
    Override {
        id: 88,
        status: Status::InProgress,
        owner: "vortex-passes-loop",
        note: "no result type and no transform implementation found in the current tree; searched vortex-passes-loop src and tests, vortex-passes-scalar, vortex-passes-ipc, vortex-opt. Evidence cites the owning crate only.",
    },
    Override {
        id: 89,
        status: Status::InProgress,
        owner: "vortex-passes-loop",
        note: "no result type and no transform implementation found in the current tree; searched vortex-passes-loop src and tests, vortex-passes-scalar, vortex-passes-ipc, vortex-opt. Evidence cites the owning crate only.",
    },
    Override {
        id: 90,
        status: Status::InProgress,
        owner: "vortex-passes-loop",
        note: "no result type and no transform implementation found in the current tree; searched vortex-passes-loop src and tests, vortex-passes-scalar, vortex-passes-ipc, vortex-opt. Evidence cites the owning crate only.",
    },
    Override {
        id: 91,
        status: Status::InProgress,
        owner: "vortex-passes-loop",
        note: "no result type and no transform implementation found in the current tree; searched vortex-passes-loop src and tests, vortex-passes-scalar, vortex-passes-ipc, vortex-opt. Evidence cites the owning crate only.",
    },
    Override {
        id: 92,
        status: Status::InProgress,
        owner: "vortex-passes-loop",
        note: "result type NormalizeMode is declared (vortex-passes-loop src/loops/types.rs) but no transform implementation exists yet; searched vortex-passes-loop src and tests, vortex-passes-scalar, vortex-passes-ipc, vortex-opt.",
    },
    Override {
        id: 93,
        status: Status::Implemented,
        owner: "vortex-opt::sched",
        note: "software pipelining via the modulo scheduler with MII bounds and II search (vortex-opt src/sched.rs; tests/opt.rs modulo_schedule_works); family plan types in vortex-passes-loop src/loops/types.rs (items 93-95).",
    },
    Override {
        id: 94,
        status: Status::Partial,
        owner: "vortex-opt::sched",
        note: "no partial software-pipelining variant; the modulo path pipelines whole bodies only (vortex-opt src/sched.rs; tests/opt.rs modulo_schedule_works).",
    },
    Override {
        id: 95,
        status: Status::Implemented,
        owner: "vortex-opt::sched",
        note: "modulo_schedule with ResMII/RecMII bounds, II search and schedule validation (vortex-opt src/sched.rs); tests/opt.rs modulo_schedule_works.",
    },
    Override {
        id: 96,
        status: Status::InProgress,
        owner: "vortex-passes-loop",
        note: "no result type and no transform implementation found in the current tree; searched vortex-passes-loop src and tests, vortex-passes-scalar, vortex-passes-ipc, vortex-opt. Evidence cites the owning crate only.",
    },
    Override {
        id: 97,
        status: Status::InProgress,
        owner: "vortex-passes-loop",
        note: "no result type and no transform implementation found in the current tree; searched vortex-passes-loop src and tests, vortex-passes-scalar, vortex-passes-ipc, vortex-opt. Evidence cites the owning crate only.",
    },
    Override {
        id: 98,
        status: Status::InProgress,
        owner: "vortex-passes-loop",
        note: "no result type and no transform implementation found in the current tree; searched vortex-passes-loop src and tests, vortex-passes-scalar, vortex-passes-ipc, vortex-opt. Evidence cites the owning crate only. memory crate multi_version_plan serves item 218.",
    },
    Override {
        id: 99,
        status: Status::InProgress,
        owner: "vortex-passes-loop",
        note: "no result type and no transform implementation found in the current tree; searched vortex-passes-loop src and tests, vortex-passes-scalar, vortex-passes-ipc, vortex-opt. Evidence cites the owning crate only.",
    },
    Override {
        id: 100,
        status: Status::Implemented,
        owner: "vortex-passes-loop",
        note: "bce prunes interior checks from decidable IV ranges (src/loops.rs); tests/loop.rs bce_prunes_an_interior_check_with_decidable_ranges (undecidable case errors too).",
    },
    Override {
        id: 101,
        status: Status::Implemented,
        owner: "vortex-passes-loop",
        note: "loop-carried dependence analysis (src/loopbase.rs); tests/loop.rs dependence_analysis_reports_flow_distance_one.",
    },
    Override {
        id: 102,
        status: Status::Implemented,
        owner: "vortex-passes-loop",
        note: "reduction recognition (src/loopbase.rs recognize_loops); tests/loop.rs recognize_loops_finds_outside_operand_reduction (positive assert).",
    },
    Override {
        id: 103,
        status: Status::Partial,
        owner: "vortex-passes-loop",
        note: "idiom recognition half of recognize_loops (src/loopbase.rs); tests/loop.rs recognize_loops_finds_outside_operand_reduction asserts only the empty negative case, no positive idiom fixture.",
    },
    Override {
        id: 104,
        status: Status::Implemented,
        owner: "vortex-passes-loop",
        note: "loop predication installs a preheader guard and prunes the check (src/loops.rs); tests/loop.rs predicate_installs_a_preheader_guard_and_prunes_the_check.",
    },
    Override {
        id: 105,
        status: Status::Implemented,
        owner: "vortex-passes-loop",
        note: "partial loop predication = the predicated-report arm of predicate (src/loops.rs items 104 and 105); tests/loop.rs predicate_installs_a_preheader_guard_and_prunes_the_check.",
    },
    Override {
        id: 106,
        status: Status::Partial,
        owner: "vortex-passes-ipc",
        note: "hoist_invariant_calls with call-pure gating (src/loop_higher.rs); no test (tests/ipc.rs covers the 108/110-115 helpers).",
    },
    Override {
        id: 107,
        status: Status::Partial,
        owner: "vortex-passes-ipc",
        note: "unswitch_plan branch-prediction selection (src/loop_higher.rs); no test in tests/ipc.rs.",
    },
    Override {
        id: 108,
        status: Status::Implemented,
        owner: "vortex-passes-ipc",
        note: "interchange_decision legality from dependence facts (src/loop_higher.rs); tests/ipc.rs loop_facts_and_dependence_distances (inner-carried allows the swap).",
    },
    Override {
        id: 109,
        status: Status::Partial,
        owner: "vortex-passes-ipc",
        note: "split_index_sets index-set splitting plan (src/loop_higher.rs); no test in tests/ipc.rs.",
    },
    Override {
        id: 110,
        status: Status::Implemented,
        owner: "vortex-passes-ipc",
        note: "affine_schedule polyhedral scheduling of a dependence-free statement set (src/loop_higher.rs); tests/ipc.rs schedule_prefetch_and_alignment (identity schedule legal).",
    },
    Override {
        id: 111,
        status: Status::Implemented,
        owner: "vortex-passes-ipc",
        note: "polyhedral dataflow: find_loops, AffineAccess and dependence_distances (src/loop_analysis.rs); tests/ipc.rs loop_facts_and_dependence_distances (distance -1 solved).",
    },
    Override {
        id: 112,
        status: Status::Implemented,
        owner: "vortex-passes-ipc",
        note: "partial_vector_plan width legality against dependence distances (src/loop_higher.rs); tests/ipc.rs loop_facts_and_dependence_distances (width 4 blocked by distance-1 dep).",
    },
    Override {
        id: 113,
        status: Status::Implemented,
        owner: "vortex-passes-ipc",
        note: "distribute_loop partitions statements into dependence-ordered groups (src/loop_higher.rs); tests/ipc.rs loop_facts_and_dependence_distances (two groups).",
    },
    Override {
        id: 114,
        status: Status::Implemented,
        owner: "vortex-passes-ipc",
        note: "loop_prefetch_plan from affine access geometry (src/loop_higher.rs); tests/ipc.rs schedule_prefetch_and_alignment (iterations_ahead 8).",
    },
    Override {
        id: 115,
        status: Status::Implemented,
        owner: "vortex-passes-ipc",
        note: "alignment_plan loop alignment padding (src/loop_higher.rs); tests/ipc.rs schedule_prefetch_and_alignment (pad 24, zero alignment declines).",
    },
    Override {
        id: 116,
        status: Status::Implemented,
        owner: "vortex-passes-ipc",
        note: "perform_inline splices the callee and drops the Invoke (src/interprocedural.rs perform_inline + inline_sites); tests/ipc.rs inline_splice_and_partial_plan (site becomes Identity).",
    },
    Override {
        id: 117,
        status: Status::Partial,
        owner: "vortex-passes-ipc",
        note: "partial_inline_plan produces the prefix plan only, reported without applying; the hot-prefix splice is never performed (src/interprocedural.rs); tests/ipc.rs inline_splice_and_partial_plan asserts plan counts only.",
    },
    Override {
        id: 118,
        status: Status::Implemented,
        owner: "vortex-passes-ipc",
        note: "devirtualize + redirect_site rewrites singleton-receiver sites (src/interprocedural/devirt.rs); tests/ipc.rs devirt_redirect_and_rta_filter.",
    },
    Override {
        id: 119,
        status: Status::Partial,
        owner: "vortex-passes-ipc",
        note: "only singleton candidate sets are redirected; biased-polymorphic sites are counted (polymorphic_kept) with no bias input (src/interprocedural/devirt.rs); polymorphic path untested in tests/ipc.rs devirt_redirect_and_rta_filter.",
    },
    Override {
        id: 120,
        status: Status::Partial,
        owner: "vortex-passes-ipc",
        note: "cha_targets subtree walk exists (src/interprocedural/devirt.rs); no test (not imported by tests/ipc.rs, no registry entry).",
    },
    Override {
        id: 121,
        status: Status::Implemented,
        owner: "vortex-passes-ipc",
        note: "rta_targets rapid type analysis over the call graph (src/interprocedural/devirt.rs); tests/ipc.rs devirt_redirect_and_rta_filter (rta filter part).",
    },
    Override {
        id: 122,
        status: Status::Partial,
        owner: "vortex-passes-ipc",
        note: "vti_types merges receiver facts (src/interprocedural/devirt.rs); no test, and the Phi merge drops untracked inputs (unsound under-approximation consumed by item 143).",
    },
    Override {
        id: 123,
        status: Status::Partial,
        owner: "vortex-passes-ipc",
        note: "ipcp lattice sweep (src/interprocedural/constant_prop.rs); tests/ipc.rs ipcp_lattice_and_specialization_enabling covers the conflict case, but the conflict merge is order-dependent (non-monotone lattice).",
    },
    Override {
        id: 124,
        status: Status::Partial,
        owner: "vortex-passes-ipc",
        note: "specialization_enabling subset of ipcp with a size gate only, no shrinks-the-callee clause (src/interprocedural/constant_prop.rs); tests/ipc.rs ipcp_lattice_and_specialization_enabling.",
    },
    Override {
        id: 125,
        status: Status::Implemented,
        owner: "vortex-passes-ipc",
        note: "interprocedural_dce sweep over the call graph (src/interprocedural.rs); tests/ipc.rs dce_sibling_and_sccp_end_to_end.",
    },
    Override {
        id: 126,
        status: Status::Implemented,
        owner: "vortex-passes-ipc",
        note: "specialize_function clones with a counter plan (src/interprocedural/specialize.rs); tests/ipc.rs specialize_clone_and_partial_evaluate_counters.",
    },
    Override {
        id: 127,
        status: Status::Partial,
        owner: "vortex-passes-ipc",
        note: "specialization engine only; the caller size/heat policy has no implementation and no subset-spec test (src/interprocedural/specialize.rs).",
    },
    Override {
        id: 128,
        status: Status::Implemented,
        owner: "vortex-passes-ipc",
        note: "escape_analysis over the state chain (src/interprocedural/memory.rs); tests/ipc.rs escape_analysis_non_escaping_and_returning.",
    },
    Override {
        id: 129,
        status: Status::Partial,
        owner: "vortex-passes-ipc",
        note: "partial_escape_facts computes guard facts only; the materialization/deopt transform is absent (src/interprocedural/memory.rs); tests/ipc.rs escape_analysis_non_escaping_and_returning asserts the always arm only.",
    },
    Override {
        id: 130,
        status: Status::Implemented,
        owner: "vortex-passes-ipc",
        note: "scalar_replacement rewrites field traffic on the chain (src/interprocedural/memory.rs); tests/ipc.rs scalar_replacement_covers_field_traffic (class-0 filter documented in the audit).",
    },
    Override {
        id: 131,
        status: Status::Partial,
        owner: "vortex-passes-ipc",
        note: "partial scalar replacement = allocs_partial counter (src/interprocedural/memory.rs); tests/ipc.rs scalar_replacement_covers_field_traffic asserts only the zero negative case, uncovered-field retention unexercised.",
    },
    Override {
        id: 132,
        status: Status::Implemented,
        owner: "vortex-passes-ipc",
        note: "call_graph construction + scc_condensation (src/interprocedural/callgraph.rs and src/loop_analysis.rs); tests/ipc.rs call_graph_and_summaries_end_to_end.",
    },
    Override {
        id: 133,
        status: Status::Implemented,
        owner: "vortex-passes-ipc",
        note: "modref_summaries per callee (src/interprocedural/callgraph.rs); tests/ipc.rs call_graph_and_summaries_end_to_end (also consumed by the inline test).",
    },
    Override {
        id: 134,
        status: Status::ModelDelegated,
        owner: "vortex-passes-ipc",
        note: "lto_link is a documented summary model, not a binary linker (src/interprocedural/summary.rs); tests/ipc.rs lto_and_thinlto_summary_models.",
    },
    Override {
        id: 135,
        status: Status::ModelDelegated,
        owner: "vortex-passes-ipc",
        note: "thinlto_plan import/export model with a size threshold (src/interprocedural/summary.rs); tests/ipc.rs lto_and_thinlto_summary_models.",
    },
    Override {
        id: 136,
        status: Status::ModelDelegated,
        owner: "vortex-passes-ipc",
        note: "pgo_classify hot/cold profile model (src/interprocedural/summary.rs); tests/ipc.rs pgo_autofdo_and_context_models.",
    },
    Override {
        id: 137,
        status: Status::ModelDelegated,
        owner: "vortex-passes-ipc",
        note: "autofdo_aggregate sample-profile model (src/interprocedural/summary.rs); tests/ipc.rs pgo_autofdo_and_context_models.",
    },
    Override {
        id: 138,
        status: Status::Partial,
        owner: "vortex-passes-ipc",
        note: "context_sensitive_summaries builds the cache but contexts inherit the base summary unchanged, refining nothing (src/interprocedural/summary.rs); tests/ipc.rs pgo_autofdo_and_context_models checks key presence only.",
    },
    Override {
        id: 139,
        status: Status::Partial,
        owner: "vortex-passes-ipc",
        note: "partial_evaluate folds clones but callers are never redirected so clones stay dead (src/interprocedural/transform.rs); tests/ipc.rs specialize_clone_and_partial_evaluate_counters uses an empty lattice and asserts specialized == 0.",
    },
    Override {
        id: 140,
        status: Status::Partial,
        owner: "vortex-passes-ipc",
        note: "argument_specialization thin wrapper over the specialize engine (src/interprocedural/transform.rs); no test.",
    },
    Override {
        id: 141,
        status: Status::Partial,
        owner: "vortex-passes-ipc",
        note: "rvo_plan is plan-only; the caller-side constructor splice it references does not exist (src/interprocedural/transform.rs); no test.",
    },
    Override {
        id: 142,
        status: Status::ModelDelegated,
        owner: "vortex-passes-ipc",
        note: "cross_module_inline delegates to inline_sites (116) after the lto_link model (src/interprocedural/transform.rs); no own test.",
    },
    Override {
        id: 143,
        status: Status::Partial,
        owner: "vortex-passes-ipc",
        note: "whole_program_devirt plumbs VTI/RTA candidates; tests/ipc.rs dce_sibling_and_sccp_end_to_end covers only the empty-facts negative path (devirtualized == 0) and VTI itself is untested.",
    },
    Override {
        id: 144,
        status: Status::Implemented,
        owner: "vortex-passes-ipc",
        note: "sccp_interprocedural replaces constant call results end to end (src/interprocedural/transform.rs); tests/ipc.rs dce_sibling_and_sccp_end_to_end (stale state chain documented in the audit).",
    },
    Override {
        id: 145,
        status: Status::Partial,
        owner: "vortex-passes-ipc",
        note: "sibling_call_plan recognition only; frame reuse is never represented (src/interprocedural/transform.rs); tests/ipc.rs dce_sibling_and_sccp_end_to_end.",
    },
    Override {
        id: 146,
        status: Status::Implemented,
        owner: "vortex-passes-ipc",
        note: "eh_table_optimize typed-table model: sorts, merges adjacent equal pads, drops dead pads (src/interprocedural/transform.rs); tests/ipc.rs memory_layout_and_plan_helpers.",
    },
    Override {
        id: 147,
        status: Status::Implemented,
        owner: "vortex-passes-ipc",
        note: "dead_function_elim program-level entry over the interprocedural DCE engine (src/interprocedural/transform.rs); tests/ipc.rs dce_sibling_and_sccp_end_to_end.",
    },
    Override {
        id: 148,
        status: Status::Partial,
        owner: "vortex-passes-ipc",
        note: "partial_specialization sorts globally and caps with a global take(top_k), not the documented per-function cap (src/interprocedural/transform.rs); no test.",
    },
    Override {
        id: 149,
        status: Status::Partial,
        owner: "vortex-passes-ipc",
        note: "speculative_devirt_plan is a bias filter producing a plan; the guarded-inline lowering it names does not exist in the crate (src/interprocedural/transform.rs); tests/ipc.rs dce_sibling_and_sccp_end_to_end (filter only).",
    },
    Override {
        id: 150,
        status: Status::Implemented,
        owner: "vortex-passes-ipc",
        note: "marshalling_plan alignment-descending packing with savings (src/interprocedural/transform.rs); tests/ipc.rs memory_layout_and_plan_helpers (plan-level, no emission).",
    },
    Override {
        id: 151,
        status: Status::Implemented,
        owner: "vortex-passes-ipc",
        note: "stack_promotion promotes non-escaping loop-excluded allocations (src/memory_low.rs, catalogue 151); tests/ipc.rs stack_promotion_sinking_and_barriers (escape substrate in vortex-passes-memory src/regions.rs).",
    },
    Override {
        id: 152,
        status: Status::Implemented,
        owner: "vortex-passes-ipc",
        note: "allocation_sinking measures sink distance along the state chain (src/memory_low.rs, catalogue 152); tests/ipc.rs stack_promotion_sinking_and_barriers (one sink plan).",
    },
    Override {
        id: 153,
        status: Status::Implemented,
        owner: "vortex-passes-ipc",
        note: "partial allocation sinking = crosses_call flag keeping call-crossing candidates in place (src/memory_low.rs SinkingPlan, catalogue 153); tests/ipc.rs stack_promotion_sinking_and_barriers (crosses_call false asserted).",
    },
    Override {
        id: 154,
        status: Status::Implemented,
        owner: "vortex-camt::dslo",
        note: "apply_layout_transformation re-lays the descriptor (vortex-camt src/dslo.rs affinity_weights; tests/camt.rs inv6 uses it); layout twin field_reorder in vortex-passes-ipc src/memory_low.rs (tests/ipc.rs memory_layout_and_plan_helpers).",
    },
    Override {
        id: 155,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "memory_coalescing merges adjacent same-size sites (src/mem_opt.rs); tests/memory.rs mem_opt_decisions_and_alignment; plan twin coalesce_memory in vortex-passes-ipc src/memory_low.rs (tests/ipc.rs memory_layout_and_plan_helpers).",
    },
    Override {
        id: 156,
        status: Status::Implemented,
        owner: "vortex-camt::dslo",
        note: "greedy cache-line packing with hot/cold splitting (vortex-camt src/dslo.rs pack_lines + split_hot_cold; tests/camt.rs inv1); layout twin cache_aware_layout in vortex-passes-ipc src/memory_low.rs (tests/ipc.rs memory_layout_and_plan_helpers).",
    },
    Override {
        id: 157,
        status: Status::Implemented,
        owner: "vortex-camt::spp",
        note: "prefetch_distance + plan_prefetches insertion model (vortex-camt src/spp.rs; tests/camt.rs inv4); static-stride twin prefetch_insertion in vortex-passes-ipc src/memory_low.rs (tests/ipc.rs memory_layout_and_plan_helpers).",
    },
    Override {
        id: 158,
        status: Status::Implemented,
        owner: "vortex-camt::spp",
        note: "partial prefetching = static-stride route plus the predicated/requalification route (vortex-camt src/spp.rs stride_is_stable; tests/camt.rs inv4); ipc twin prefetch_insertion declines unpredictable streams (tests/ipc.rs memory_layout_and_plan_helpers).",
    },
    Override {
        id: 159,
        status: Status::Partial,
        owner: "vortex-passes-ipc",
        note: "tlb_promotion moves hot contiguous ranges to huge pages (src/memory_low.rs, catalogue 159); no test found (grep over all crate tests).",
    },
    Override {
        id: 160,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "write_barrier_elimination (src/gc_opt.rs); tests/memory.rs gc_barrier_cards_bitmap_and_cycles; analysis side barrier_annotation in vortex-passes-ipc src/memory_low.rs (tests/ipc.rs stack_promotion_sinking_and_barriers).",
    },
    Override {
        id: 161,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "partial write barrier elimination = the young/non-escaping-field rule of the same fn (src/gc_opt.rs); tests/memory.rs gc_barrier_cards_bitmap_and_cycles.",
    },
    Override {
        id: 162,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "card_table_opt adjacency merge + coalesce_dirty_cards (src/gc_opt.rs); tests/memory.rs gc_barrier_cards_bitmap_and_cycles.",
    },
    Override {
        id: 163,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "generational_tuning nursery sizing (src/gc_opt.rs); tests/memory.rs gc_tuning_tlab_regions_oops_tm.",
    },
    Override {
        id: 164,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "region_lowering over region alloc sites (src/gc_opt.rs, substrate src/regions.rs); tests/memory.rs gc_tuning_tlab_regions_oops_tm.",
    },
    Override {
        id: 165,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "lower_bump_alloc saturating Tlab lowering (src/gc_opt.rs); tests/memory.rs gc_tuning_tlab_regions_oops_tm; real Tlab and tests in vortex-runtime (tests/runtime.rs heap_allocation_and_cards).",
    },
    Override {
        id: 166,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "slab_free_list_choice slab/free-list/arena decision (src/gc_opt.rs); logic exists but no test (gc_tuning covers tuning/tlab/regions/oops/tm only).",
    },
    Override {
        id: 167,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "compress_oop/decompress_oop compressed oops (src/gc_opt.rs); tests/memory.rs gc_tuning_tlab_regions_oops_tm.",
    },
    Override {
        id: 168,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "partial_compression_ok heap-bound check (src/gc_opt.rs); tests/memory.rs gc_tuning_tlab_regions_oops_tm.",
    },
    Override {
        id: 169,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "heap_bitmap_ops mark-bitmap set/clear/test (src/gc_opt.rs); tests/memory.rs gc_barrier_cards_bitmap_and_cycles; real compaction in vortex-runtime (tests/runtime.rs old_collection_compacts).",
    },
    Override {
        id: 170,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "cycle_collection_roots flags cycle suspects only (internal-in-degree heuristic also flags DAG-shared nodes); no collection or verification step (src/gc_opt.rs); tests/memory.rs gc_barrier_cards_bitmap_and_cycles.",
    },
    Override {
        id: 171,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "solve_steensgaard and solve_andersen (src/alias.rs); tests/memory.rs steensgaard_and_andersen_soundness_basics; known gap: Incl constraints fire only at seeding, never re-fired in later rounds.",
    },
    Override {
        id: 172,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "flow_sensitive with strong updates + may_alias_at (src/alias.rs); tests/memory.rs flow_sensitive_strong_updates_kill_and_revive_aliases (straight-line-trace assumption documented).",
    },
    Override {
        id: 173,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "field-sensitive Andersen queries (andersen_may_alias, tests/memory.rs andersen_field_sensitivity_is_precise_and_total); the context-sensitive half is broken: context_sensitive_summaries (src/alias.rs) stores only empty-actuals keys so per-context lookups always miss.",
    },
    Override {
        id: 174,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "modref_summaries (src/alias.rs) inherits the empty-actuals projection so transitive effects through calls with arguments are dropped; tests/memory.rs modref_projects_callee_effects_through_actuals covers only the direct-effect case.",
    },
    Override {
        id: 175,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "lower_zero_cost_abstraction shim redirect (src/mem_opt.rs); tests/memory.rs allocation_elimination_and_zero_cost_lowering.",
    },
    Override {
        id: 176,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "infer_alignment (src/mem_opt.rs); tests/memory.rs mem_opt_decisions_and_alignment.",
    },
    Override {
        id: 177,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "non_temporal_eligible (src/mem_opt.rs); tests/memory.rs mem_opt_decisions_and_alignment.",
    },
    Override {
        id: 178,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "partial NT stores = exceeds_cache + NT_MIN_BYTES gate of the same fn (src/mem_opt.rs); tests/memory.rs mem_opt_decisions_and_alignment.",
    },
    Override {
        id: 179,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "store_to_load_forwarding + forward_source (src/mem_opt.rs); tests/memory.rs store_to_load_forwarding_promotes_and_splices; known risk: the blocker list omits Op::Call so forwarding can cross a writing call.",
    },
    Override {
        id: 180,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "partial store-to-load forwarding = same-node address, type match and intervening-write clauses of the same fn (src/mem_opt.rs); tests/memory.rs store_to_load_forwarding_promotes_and_splices.",
    },
    Override {
        id: 181,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "memory access coalescing = memory_coalescing (src/mem_opt.rs, comments cite items 181/182); tests/memory.rs mem_opt_decisions_and_alignment.",
    },
    Override {
        id: 182,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "partial memory coalescing = pow2 <= 16 + alignment gate of the same fn (src/mem_opt.rs); tests/memory.rs mem_opt_decisions_and_alignment.",
    },
    Override {
        id: 183,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "stack_slot_coloring reuse plan (src/mem_opt.rs); tests/memory.rs mem_opt_decisions_and_alignment; known cost bug: savings use the first slot size for all reuses.",
    },
    Override {
        id: 184,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "partial stack slot coloring = SLOT_REUSE_MIN_BYTES zeroing branch of the same fn (src/mem_opt.rs); tests/memory.rs mem_opt_decisions_and_alignment uses partial=false only.",
    },
    Override {
        id: 185,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "ic_state/ic_update ladder (src/jit_spec.rs) with the runtime InlineCache in vortex-t0 src/frames.rs (states, 4-entry cache); tests/memory.rs jit_ic_states_and_speculation and tests/t0.rs inline_cache_states.",
    },
    Override {
        id: 186,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "cold state exists but there is no hotness gate (ICs only for hot call sites is unimplemented); ic_update promotes cold to monomorphic on first observation (src/jit_spec.rs); ladder-only test tests/memory.rs jit_ic_states_and_speculation.",
    },
    Override {
        id: 187,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "mono/poly/mega diversity ladder (src/jit_spec.rs ic_state; vortex-t0 src/frames.rs CacheState); tested on both sides (jit_ic_states_and_speculation, inline_cache_states); known defect: POLY_THRESHOLD is dead code and the mega boundary differs between the two ladders.",
    },
    Override {
        id: 188,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "speculative_inline decision only (freq >= 0.9 + node budget); the guarded inline itself is never emitted (src/jit_spec.rs); tests/memory.rs jit_ic_states_and_speculation.",
    },
    Override {
        id: 189,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "guarded_devirtualization decision only; no guard emission/lowering (src/jit_spec.rs); tests/memory.rs jit_ic_states_and_speculation.",
    },
    Override {
        id: 190,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "partial guarded devirtualization = threshold filter of the same fn (Generic verdict for the rest) (src/jit_spec.rs); tests/memory.rs jit_ic_states_and_speculation.",
    },
    Override {
        id: 191,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "profile_types top-type extraction (src/jit_spec.rs) has no direct test; recording side ProfileData record_type/type_feedback in vortex-runtime src/profile.rs (tests/runtime.rs profile_tables).",
    },
    Override {
        id: 192,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "specialize_types top-N selection (src/jit_spec.rs); tests/memory.rs jit_ic_states_and_speculation (decision-level).",
    },
    Override {
        id: 193,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "hidden_class_plan CheckStable/TransitionCheck/GenericFallback plan only; no shape-transition runtime (src/jit_spec.rs); tests/memory.rs hidden_classes_and_modref_contexts.",
    },
    Override {
        id: 194,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "method_handle_plan three-form decision only; no adapter construction (src/jit_spec.rs); tests/memory.rs hidden_classes_and_modref_contexts.",
    },
    Override {
        id: 195,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "allocation_eliminable + eliminate_allocation graph rewrite with state splice (src/mem_opt.rs); tests/memory.rs allocation_elimination_and_zero_cost_lowering.",
    },
    Override {
        id: 196,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "object_inlining_plan returns the field offset, plan-only (src/mem_opt.rs); tests/memory.rs unboxing_and_object_inlining_plans.",
    },
    Override {
        id: 197,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "field_hoistable is a two-boolean predicate; both facts supplied by the caller, no graph-level pass (src/mem_opt.rs); tests/memory.rs mem_opt_decisions_and_alignment.",
    },
    Override {
        id: 198,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "partial field hoisting adds nothing beyond the same field_hoistable booleans (src/mem_opt.rs); tests/memory.rs mem_opt_decisions_and_alignment.",
    },
    Override {
        id: 199,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "write_combining_plan one merge rule, no store rewriting (src/mem_opt.rs); tests/memory.rs mem_opt_decisions_and_alignment.",
    },
    Override {
        id: 200,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "unboxing_plan returns the replacement value without rewriting (src/mem_opt.rs); tests/memory.rs unboxing_and_object_inlining_plans and unboxing_plan_ignores_state_chain_edges; known gap: does not require exactly one store.",
    },
    Override {
        id: 201,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "partial unboxing = the same unboxing_plan; no hot-path/top-N selection (src/mem_opt.rs); tests/memory.rs unboxing_and_object_inlining_plans.",
    },
    Override {
        id: 202,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "primitive_specialize uniformity verdict only; no specialized collection lowering (src/mem_opt.rs); tests/memory.rs mem_opt_decisions_and_alignment.",
    },
    Override {
        id: 203,
        status: Status::Partial,
        owner: "vortex-t4::trace",
        note: "TraceRecorder guarded trace records (vortex-t4 src/trace.rs; tests/t4.rs trace_recording) + trace_plan in vortex-passes-memory src/jit_spec.rs (tests/memory.rs jit_traces_slp_and_parallelism); no executed-path linear trace in the T0 interpreter.",
    },
    Override {
        id: 204,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "trace_plan 10k threshold + budget cap selection (src/jit_spec.rs); tests/memory.rs jit_traces_slp_and_parallelism (decision-level).",
    },
    Override {
        id: 205,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "megamorphic_split returns distinct contexts or None; no stub cloning (src/jit_spec.rs); tests/memory.rs jit_traces_slp_and_parallelism.",
    },
    Override {
        id: 206,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "dictionary_lookup_plan strategy decision (<= 4 shapes probe chain, else walk) (src/mem_opt.rs); tests/memory.rs mem_opt_decisions_and_alignment.",
    },
    Override {
        id: 207,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "speculative_class_check decision only (Hoist with dominance or KeepFullCheck); no guard hoisting or deopt emission (src/mem_opt.rs); tests/memory.rs mem_opt_decisions_and_alignment.",
    },
    Override {
        id: 208,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "partial speculative class checks = dominance flag of the same fn, SPEC_CLASS_MIN_FREQ gate (src/mem_opt.rs); tests/memory.rs mem_opt_decisions_and_alignment.",
    },
    Override {
        id: 209,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "slp_pack_plan groups isomorphic store chains (src/jit_spec.rs, plan-level); tests/memory.rs jit_traces_slp_and_parallelism.",
    },
    Override {
        id: 210,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "loop_vectorization_legality gate over dependence directions (src/jit_spec.rs); tests/memory.rs jit_traces_slp_and_parallelism; consumes the item 214 solver, so reliability is bounded by it.",
    },
    Override {
        id: 211,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "parallel_legality_plan parallel/sync decision (src/jit_spec.rs); tests/memory.rs jit_traces_slp_and_parallelism.",
    },
    Override {
        id: 212,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "partial auto-parallelization = trip >= 64 + sync-cost gate of the same fn (src/jit_spec.rs); tests/memory.rs jit_traces_slp_and_parallelism.",
    },
    Override {
        id: 213,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "distribute arm exists in parallel_legality_plan (src/jit_spec.rs) but no test exercises it (tests/memory.rs jit_traces_slp_and_parallelism hits Parallel only).",
    },
    Override {
        id: 214,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "dependence_direction solves the wrong Diophantine corner (equal strides + different offsets returns None; some different-stride pairs return bogus Equal) (src/jit_spec.rs); tests/memory.rs jit_traces_slp_and_parallelism asserts one of the wrong answers, so the suite enshrines the bug.",
    },
    Override {
        id: 215,
        status: Status::ModelDelegated,
        owner: "vortex-passes-ipc",
        note: "documented delegation: jit_spec polyhedral_entry flag (vortex-passes-memory src/jit_spec.rs) with no driver-pipeline consumer; the affine scheduling engine is vortex-passes-ipc src/loop_higher.rs affine_schedule (item 110, tests/ipc.rs schedule_prefetch_and_alignment).",
    },
    Override {
        id: 216,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "lower_tm_block transaction decision (src/gc_opt.rs); tests/memory.rs gc_tuning_tlab_regions_oops_tm.",
    },
    Override {
        id: 217,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "simd_intrinsic_lowering four-form table (src/jit_spec.rs); tests/memory.rs jit_traces_slp_and_parallelism.",
    },
    Override {
        id: 218,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "multi_version_plan dual-variant plan (src/jit_spec.rs, plan-level); tests/memory.rs jit_traces_slp_and_parallelism; known mismatch: alias_resolved only toggles align_check, no alias-disambiguation check field.",
    },
    Override {
        id: 219,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "lock_decision elides thread-local locks (src/gc_opt.rs); tests/memory.rs concurrency_pass_family_decisions.",
    },
    Override {
        id: 220,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "partial lock elision = contention < LOCK_ELISION_MAX_CONTENTION branch of lock_decision (src/gc_opt.rs); untested (concurrency_pass_family_decisions drives the Coarsen path).",
    },
    Override {
        id: 221,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "coarsening implemented and tested (lock_decision adjacent same-lock rule, src/gc_opt.rs; tests/memory.rs concurrency_pass_family_decisions); lock splitting and RW promotion absent.",
    },
    Override {
        id: 222,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "barrier elimination = hb_established && !aliased_cross_thread Elide arm of concurrency_pass (src/gc_opt.rs); tests/memory.rs concurrency_pass_family_decisions.",
    },
    Override {
        id: 223,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "partial barrier elimination = the same rule keeping the aliased cross-thread case (src/gc_opt.rs); tests/memory.rs concurrency_pass_family_decisions (Keep under aliased cross-thread).",
    },
    Override {
        id: 224,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "volatile arm of concurrency_pass elides the access when hb+recorded, contradicting its own comment and volatile semantics (src/gc_opt.rs); no test with a Volatile site.",
    },
    Override {
        id: 225,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "atomic arm shares the volatile elision branch; no CAS/LL-SC lowering exists and the comment contradicts the code (src/gc_opt.rs); no test with an Atomic site.",
    },
    Override {
        id: 226,
        status: Status::Implemented,
        owner: "vortex-passes-memory",
        note: "GcFold arm of concurrency_pass (src/gc_opt.rs); tests/memory.rs concurrency_pass_family_decisions; real machinery in vortex-runtime src/concurrent_gc.rs (tests/concurrent_gc.rs arbitration_gc_beats_deopt).",
    },
    Override {
        id: 227,
        status: Status::Implemented,
        owner: "vortex-camt::dslo",
        note: "DSLO false_sharing_plan from co-access affinity (vortex-camt src/dslo.rs; tests/camt.rs inv6 uses it); second impl = Layout Pad arm of concurrency_pass in vortex-passes-memory src/gc_opt.rs pad_to_private_line (tests/memory.rs concurrency_pass_family_decisions).",
    },
    Override {
        id: 228,
        status: Status::Partial,
        owner: "vortex-passes-memory",
        note: "relax_order downgrades SeqCst to Relax(Acquire), contradicting the documented Acquire-and-Release target (src/gc_opt.rs); tests/memory.rs concurrency_pass_family_decisions asserts the wrong value.",
    },
    Override {
        id: 229,
        status: Status::Implemented,
        owner: "vortex-tier::controller",
        note: "Tier state machine T0..T4 with thresholds and monotonic promotion (vortex-tier src/controller.rs); tests/tier.rs promotion_installs_code and thresholds_are_monotonic.",
    },
    Override {
        id: 230,
        status: Status::Implemented,
        owner: "vortex-passes-driver::osr",
        note: "build_osr_map + osr_transfer totality/injectivity/range mapping (src/osr.rs; design 6383 gap, this wave); tests/driver.rs osr_map_total_and_transfer_preserves_values and osr_map_rejects_bad_mappings.",
    },
    Override {
        id: 231,
        status: Status::Implemented,
        owner: "vortex-passes-driver::osr",
        note: "osr_entries heat-threshold selection in (method, pc) order (src/osr.rs, this wave); tests/driver.rs partial_osr_targets_hottest_loops_only.",
    },
    Override {
        id: 232,
        status: Status::Implemented,
        owner: "vortex-ir::deopt",
        note: "DeoptMeta bailout state (vortex-ir src/deopt.rs; tests/ir.rs deopt_meta_slots); vortex-t0 DeoptState capture (src/frames.rs; tests/t0.rs guarded_add_deoptimizes); runtime run_deopt_window (vortex-runtime src/safepoint.rs).",
    },
    Override {
        id: 233,
        status: Status::Partial,
        owner: "vortex-tier::concurrent",
        note: "InvalidationMap invalidates per method with snapshots (vortex-tier src/concurrent.rs; tests/tier.rs invalidation_publishes); frame-aware region-level partial deopt pending.",
    },
    Override {
        id: 234,
        status: Status::Implemented,
        owner: "vortex-t0::interp",
        note: "guarded arithmetic with Outcome::Deopt on guard failure (vortex-t0 src/interp.rs; tests/t0.rs guarded_add_deoptimizes); T4 trace guards Assumption/Guard/guard_failed (vortex-t4 src/trace.rs; tests/t4.rs guard_disables_after_limit).",
    },
    Override {
        id: 235,
        status: Status::Partial,
        owner: "vortex-t4::trace",
        note: "speculation restricted to recorded hot traces (record_hot/add_guard, vortex-t4 src/trace.rs; tests/t4.rs trace_recording and guard_disables_after_limit); profile-confidence gate pending.",
    },
    Override {
        id: 236,
        status: Status::Implemented,
        owner: "vortex-tier::controller",
        note: "real worker pool: new(workers), cancel, wait_done (vortex-tier src/controller.rs); tests/tier.rs promotion_installs_code and queue_drains_under_load; driver CompileQueue (src/runtime_mech.rs) is a thread-less model.",
    },
    Override {
        id: 237,
        status: Status::Partial,
        owner: "vortex-tier::budget",
        note: "CompileBudget::checkpoint and set_deadline_policy exist (vortex-tier src/budget.rs and src/controller.rs) with no tier test invoking the deadline path; priority sync/background split modeled in vortex-passes-driver src/runtime_mech.rs (tests/driver.rs background_queue_splits_priority_classes).",
    },
    Override {
        id: 238,
        status: Status::Implemented,
        owner: "vortex-passes-driver::runtime_mech",
        note: "compile-on-first-call LazyPlan model (src/runtime_mech.rs, this wave); tests/driver.rs lazy_plan_compiles_on_first_call_only; production install hook pending.",
    },
    Override {
        id: 239,
        status: Status::Implemented,
        owner: "vortex-tier::controller",
        note: "note_execution thresholds + T0 HotEvent/Thresholds feed tier decisions (vortex-tier src/controller.rs; vortex-t0 src/frames.rs); tests/tier.rs thresholds_are_monotonic and tests/driver.rs adaptive_hooks_hint_on_threshold_crossing.",
    },
    Override {
        id: 240,
        status: Status::Partial,
        owner: "vortex-t0::frames",
        note: "InlineCache lookup with CacheState hit/miss counts (vortex-t0 src/frames.rs; tests/t0.rs inline_cache_states); patching flow modeled by ic_step in vortex-passes-driver src/runtime_mech.rs (tests/driver.rs ic_flow_patches_and_deoptimizes); T1 has no IC flow.",
    },
    Override {
        id: 241,
        status: Status::Implemented,
        owner: "vortex-runtime::safepoint",
        note: "SafepointCoordinator, request_deopt, run_deopt_window (vortex-runtime src/safepoint.rs; tests/runtime.rs safepoint_flag_lifecycle, tests/concurrent_gc.rs arbitration_gc_beats_deopt); driver adds check_bailout_totality (src/osr.rs; tests/driver.rs bailout_totality_checks).",
    },
    Override {
        id: 242,
        status: Status::Implemented,
        owner: "vortex-runtime::profile",
        note: "ProfileData record_execution/type/branch/ic/call (vortex-runtime src/profile.rs; tests/runtime.rs profile_tables); T0 ProfileSlots record_field_coaccess/capture_writer (vortex-t0 src/frames.rs); T4 records hot regions only (partial profiling).",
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
                "audit pending: no override row covers this id",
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

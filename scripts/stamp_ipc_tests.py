#!/usr/bin/env python3
"""Stamps the vortex-passes-ipc test file per cep_lint CEP-LINT-FUNC-BLOCK
(min_body_statements=5) and CEP-LINT-DOC-ID (>10 statements).

Test functions get the full CEP block plus a JIT-aNN Rosetta id taken
from the free a281.. run (a160..a199 is the crate's src catalogue window;
a281..a336 is unclaimed repo-wide). Fixture builders get blocks only:
they are under the 10-statement DOC-ID threshold, so no registry id.
Content mirrors each test's real assertions, following the camt/dice
test-stamp convention (FAILURE: a failed assert aborts the binary).
"""
import re

PATH = "/home/z/my-project/crates/vortex-passes-ipc/tests/ipc.rs"

FAILURE = "A failed assert aborts the test binary."
COST = "Test-only; runtime cost irrelevant."
EVID = "cargo test -p vortex-passes-ipc"

TESTS = [
    ("call_graph_and_summaries_end_to_end",
     "Checks call graph construction, callee classification, and the module summary on the main+adder fixture.",
     "Catalogue 106 and 133 must agree on callers, purity, and node counts before the other passes trust them.",
     "The fixture's single call site targets function index 1."),
    ("inline_splice_and_partial_plan",
     "Splices the adder into its caller and prices a partial inline plan on a two-site caller.",
     "Catalogue 108 and 109 splice and site profitability must keep the ET-SoN effect chain valid.",
     "Inlined bodies renumber nodes without renaming state edges."),
    ("escape_analysis_non_escaping_and_returning",
     "Classifies non-escaping and returning allocations and derives their escape facts.",
     "Catalogue 111 and 112 facts gate stack promotion and scalar replacement downstream.",
     "Fixture allocations expose all successors through walked data edges."),
    ("scalar_replacement_covers_field_traffic",
     "Scalar-replaces a two-field aggregate and counts the bypassed stores.",
     "Catalogue 113 must cover all field traffic or leave the allocation untouched.",
     "Both stores and both loads touch distinct fields of one allocation."),
    ("ipcp_lattice_and_specialization_enabling",
     "Propagates the 7/5 constants through the lattice and flags const and specialization-enabling formals.",
     "Catalogue 115 must prove const formals so specialization can clone the adder.",
     "A depth-16 lattice is deep enough for the straight-line chain."),
    ("specialize_clone_and_partial_evaluate_counters",
     "Clones the adder under the 7/5 constant map and runs partial evaluation over the clone.",
     "Catalogue 116 and 144 clone naming and folding must be deterministic.",
     "The clone appends as function 2 with the .f0=7.f1=5 suffix."),
    ("devirt_redirect_and_rta_filter",
     "Redirects a direct devirtualization candidate and filters RTA targets through the class hierarchy.",
     "Catalogue 117 and 119 must keep devirtualization candidate sets exact.",
     "The fixture invoke carries no receiver, so RTA reduces to the owner."),
    ("lto_and_thinlto_summary_models",
     "Links two unit summaries and plans ThinLTO imports on the fixture module.",
     "Catalogue 134 and 135 exchange models must flag the duplicate export and resolve the rest.",
     "u0 and u1 export f with conflicting function indices."),
    ("pgo_autofdo_and_context_models",
     "Aggregates AutoFDO profiles, classifies hotness, and builds context-sensitive summaries.",
     "Catalogue 136, 137, and 138 profile models drive inline and specialization priorities.",
     "Profile counts clear the hot threshold on the adder path."),
    ("stack_promotion_sinking_and_barriers",
     "Promotes the fixture allocation to the stack, sinks its deallocation, and annotates barriers.",
     "Catalogue 121, 122, and 154 must keep the effect chain ordered while removing heap traffic.",
     "The allocation never escapes the fixture function."),
    ("loop_facts_and_dependence_distances",
     "Finds the fixture loop, solves dependence distances, and prices interchange, vectorization, and distribution.",
     "Catalogue 124, 126, and 127 must read one dependence oracle so their decisions agree.",
     "Stride-1 accesses bound iteration distances at four."),
    ("schedule_prefetch_and_alignment",
     "Solves the affine schedule for a dependence-free pair and prices prefetch and alignment.",
     "Catalogue 128, 130, and 131 helpers must report exact geometry or decline the plan.",
     "Cache lines are 64 bytes with an eight-iteration prefetch window."),
    ("memory_layout_and_plan_helpers",
     "Reorders fields, packs cache lines, coalesces accesses, plans marshalling, and trims the EH table.",
     "Catalogue 154, 155, 156, and 157 layout helpers are pure functions with exact contracts.",
     "Alignments are powers of two and access counts fit u64."),
    ("dce_sibling_and_sccp_end_to_end",
     "Runs DCE, sibling-call planning, speculative and whole-program devirtualization, SCCP, and final DCE in sequence.",
     "Catalogue 140, 141, 142, 144, and 145 compose: the SCCP constant return feeds the final DCE sweep.",
     "SCCP replaces the adder's only call site before the final DCE."),
]

FIXTURES = [
    ("adder_graph",
     ["/// The straight-line pure callee `fn add(a, b) = a + b`."],
     "Builds the straight-line pure adder fixture graph.",
     "Every interprocedural test needs a tiny pure callee with two formals.",
     "The callee reference is ConstInt(1), matching the module push order.",
     "Cannot fail; the builder constructs a total fixture.",
     "O(1)."),
    ("caller_graph",
     ["/// The caller graph `fn main() = add(7, 5)`; returns the graph and site."],
     "Builds the `main` fixture that invokes the adder with 7 and 5.",
     "Gives the pass tests a root function with exactly one direct call site.",
     "The invoke footprint is zero and the callee index is 1.",
     "Cannot fail; the builder constructs a total fixture.",
     "O(1)."),
]


def block(what, why, assumes, failure, cost, rid=None):
    lines = [
        "// CEP:WHAT " + what,
        "// CEP:WHY " + why,
        "// CEP:STATUS complete",
        "// CEP:FAILURE " + failure,
        "// CEP:ASSUMES " + assumes,
        "// CEP:COST " + cost,
    ]
    if rid:
        lines.append("// CEP:ID: " + rid)
    lines.append("// CEP:EVIDENCE " + EVID)
    return "\n".join(lines)


def main():
    src = open(PATH, encoding="utf-8").read()
    n = 0
    for name, what, why, assumes in TESTS:
        n += 1
        rid = "JIT-a%03d" % (280 + n)
        anchor = "#[test]\nfn %s(" % name
        assert src.count(anchor) == 1, name
        src = src.replace(anchor, block(what, why, assumes, FAILURE, COST, rid) + "\n" + anchor)
    for name, docs, what, why, assumes, failure, cost in FIXTURES:
        anchor = "\nfn %s(" % name
        assert src.count(anchor) == 1, name
        prefix = "".join(d + "\n" for d in docs)
        src = src.replace(prefix + anchor.lstrip("\n"),
                          prefix + block(what, why, assumes, failure, cost) + "\n" + anchor.lstrip("\n"))
    open(PATH, "w", encoding="utf-8").write(src)
    print("stamped %d tests (JIT-a281..JIT-a%03d) and %d fixtures"
          % (len(TESTS), 280 + len(TESTS), len(FIXTURES)))


if __name__ == "__main__":
    main()

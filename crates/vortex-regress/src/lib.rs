// CEP:FILE crates/vortex-regress/src/lib.rs
// CEP:WHAT Crate root for the regression matrices: Matrix A over the
//        catalogue ledger (BUG-1 ledger drift) and Matrix B over the
//        driver's public pipeline API (BUG-2 wiring gap), both audited
//        against the 61.3 50-test quota by the shared harness.
// CEP:WHY 61.3 requires exactly 50 variation tests per confirmed bug and
//        61.4.1 caps the happy path at 5%; a dedicated crate with a
//        machine-audited harness makes both quotas executable rather
//        than review-checked.
// CEP:CLASS CEP-2 (Test Harness)
// CEP:STATUS complete
// CEP:FAILURE Cases assert and abort the test binary on contract
//        violations; the harness panics on quota or probe-anchor breaks
//        (invariant break per doc standard 3.5).
// CEP:ASSUMES Tests assert only DOCUMENTED public contracts of
//        vortex-passes-driver and vortex-ir; the source probes read the
//        sibling catalogue.rs verbatim through include_str! and never
//        mutate it.
// CEP:COST Test-only crate; zero runtime cost in the workspace build.
// CEP:EVIDENCE cargo test -p vortex-regress
//! VORTEX regression matrices (standard.md 61.3: the 50-Test Rule).

#![forbid(unsafe_code)]

pub mod harness;

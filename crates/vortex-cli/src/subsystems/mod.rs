// CEP:FILE crates/vortex-cli/src/subsystems/mod.rs
// CEP:WHAT The Part IV subsystem exercise registry: name parsing, the
//        dispatch contract shared by the eight exercise modules, and the
//        sequential all-runner with its final summary table.
// CEP:WHY Every Part IV crate must be reachable and demonstrable from
//        the single driver binary; the runner is the one place that
//        maps exercise outcomes to the CLI exit contract.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE Each exercise reports failure through Result; the
//        all-runner prints the summary table and keeps the non-zero
//        exit contract when any exercise fails.
// CEP:ASSUMES Exercises are deterministic, single-threaded, and free of
//        host side effects, so sequential batch runs are reproducible.
// CEP:COST O(sum of the selected exercise costs).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem all
//! Part IV subsystem exercises behind the `vortex subsystem` commands.
//!
//! One module per subsystem crate, each adapting the crate's own test
//! suite into a real end-to-end exercise of its core public API. The
//! enum below is the wiring contract: adding a subsystem means adding
//! one variant, one module, and one dispatch arm.

pub mod aegis;
pub mod babel;
pub mod camt;
pub mod chronon;
pub mod dice;
pub mod dualis;
pub mod kernelis;
pub mod phoenix;

/// One wired Part IV subsystem exercise target.
// CEP:WHAT Names the eight Part IV subsystems and their run order.
// CEP:WHY The CLI parses names, the list command prints statuses, and
//        the all-runner iterates in one canonical order.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; parsing returns Option instead of guessing.
// CEP:ASSUMES None.
// CEP:COST O(1) per operation.
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystems
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subsystem {
    /// DICE incremental re-optimization (crates/vortex-dice).
    Dice,
    /// CAMT memory transformation pipeline (crates/vortex-camt).
    Camt,
    /// Dualis AOT/JIT validity engine (crates/vortex-dualis).
    Dualis,
    /// Kernelis guest containment kernel (crates/vortex-kernelis).
    Kernelis,
    /// Aegis check elimination and leases (crates/vortex-aegis).
    Aegis,
    /// Chronon record and replay (crates/vortex-chronon).
    Chronon,
    /// Babel polyglot shared heap (crates/vortex-babel).
    Babel,
    /// Phoenix code swap pipeline (crates/vortex-phoenix).
    Phoenix,
}

impl Subsystem {
    /// The eight subsystems in all-runner order.
    pub const ALL: [Subsystem; 8] = [
        Subsystem::Dice,
        Subsystem::Camt,
        Subsystem::Dualis,
        Subsystem::Kernelis,
        Subsystem::Aegis,
        Subsystem::Chronon,
        Subsystem::Babel,
        Subsystem::Phoenix,
    ];

    /// The canonical lowercase CLI name.
    // CEP:WHAT Maps one variant to its CLI name.
    // CEP:WHY Names are the user-facing contract of the subcommand.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo run -p vortex-cli -- subsystems
    pub fn name(self) -> &'static str {
        match self {
            Subsystem::Dice => "dice",
            Subsystem::Camt => "camt",
            Subsystem::Dualis => "dualis",
            Subsystem::Kernelis => "kernelis",
            Subsystem::Aegis => "aegis",
            Subsystem::Chronon => "chronon",
            Subsystem::Babel => "babel",
            Subsystem::Phoenix => "phoenix",
        }
    }

    /// The workspace crate that backs the exercise.
    // CEP:WHAT Maps one variant to its crate name.
    // CEP:WHY The list command names the crate each exercise drives.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo run -p vortex-cli -- subsystems
    pub fn crate_name(self) -> &'static str {
        match self {
            Subsystem::Dice => "vortex-dice",
            Subsystem::Camt => "vortex-camt",
            Subsystem::Dualis => "vortex-dualis",
            Subsystem::Kernelis => "vortex-kernelis",
            Subsystem::Aegis => "vortex-aegis",
            Subsystem::Chronon => "vortex-chronon",
            Subsystem::Babel => "vortex-babel",
            Subsystem::Phoenix => "vortex-phoenix",
        }
    }

    /// The one-line wiring status shown by the list command.
    // CEP:WHAT Describes what each exercise demonstrates.
    // CEP:WHY The list must say what is wired before anything runs.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo run -p vortex-cli -- subsystems
    pub fn status(self) -> &'static str {
        match self {
            Subsystem::Dice => "wired: persist, redefinition, incremental reopt vs full recompute",
            Subsystem::Camt => "wired: ET-SoN fixture, GSC plus SPP memory pass pipeline",
            Subsystem::Dualis => "wired: ledger, guarded dispatch across world modes, TA decisions",
            Subsystem::Kernelis => "wired: env lifecycle, budget, leases, retire grace, destroy",
            Subsystem::Aegis => "wired: proof solving, elimination pass, lease lifecycle",
            Subsystem::Chronon => "wired: record, forward replay, backward step to snapshot",
            Subsystem::Babel => "wired: heap alloc, lenses, interop, young collect rebind",
            Subsystem::Phoenix => "wired: safepoint pipeline, migration, publish, residency",
        }
    }

    /// Parses one CLI name into a target.
    // CEP:WHAT Parses the subcommand argument.
    // CEP:WHY Unknown names must be refused, never guessed.
    // CEP:STATUS complete
    // CEP:FAILURE None for an unknown name, which the caller maps to
    //        exit code 2.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo run -p vortex-cli -- subsystem dice
    pub fn parse(text: &str) -> Option<Subsystem> {
        match text {
            "dice" => Some(Subsystem::Dice),
            "camt" => Some(Subsystem::Camt),
            "dualis" => Some(Subsystem::Dualis),
            "kernelis" => Some(Subsystem::Kernelis),
            "aegis" => Some(Subsystem::Aegis),
            "chronon" => Some(Subsystem::Chronon),
            "babel" => Some(Subsystem::Babel),
            "phoenix" => Some(Subsystem::Phoenix),
            _ => None,
        }
    }
}

/// Runs the exercise of one subsystem and returns its one-line summary.
// CEP:WHAT Dispatches one target to its exercise module.
// CEP:WHY The enum-to-module wiring lives in exactly one place.
// CEP:STATUS complete
// CEP:FAILURE The exercise's typed failure text propagates unchanged.
// CEP:ASSUMES None.
// CEP:COST O(the one exercise).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem dice
pub fn dispatch(target: Subsystem) -> Result<String, String> {
    match target {
        Subsystem::Dice => dice::exercise(),
        Subsystem::Camt => camt::exercise(),
        Subsystem::Dualis => dualis::exercise(),
        Subsystem::Kernelis => kernelis::exercise(),
        Subsystem::Aegis => aegis::exercise(),
        Subsystem::Chronon => chronon::exercise(),
        Subsystem::Babel => babel::exercise(),
        Subsystem::Phoenix => phoenix::exercise(),
    }
}

/// Runs every exercise in sequence and prints the final summary table.
// CEP:WHAT The `subsystem all` batch runner.
// CEP:WHY One command must prove the whole Part IV surface composes,
//        with a per-exercise verdict and a machine-readable table.
// CEP:STATUS complete
// CEP:FAILURE Continues past a failing exercise, prints FAIL with the
//        reason, and returns 1; returns 0 only when all eight pass.
// CEP:ASSUMES Exercises are independent, so one failure does not
//        invalidate the others.
// CEP:COST O(all eight exercises).
// CEP:ID: CS-a19
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem all
pub fn run_all() -> i32 {
    let mut rows: Vec<(&'static str, &'static str, String)> = Vec::new();
    let mut failed = 0usize;
    for target in Subsystem::ALL {
        let outcome = dispatch(target);
        match outcome {
            Ok(summary) => {
                println!("[PASS] {}", target.name());
                rows.push((target.name(), "PASS", summary));
            }
            Err(reason) => {
                println!("[FAIL] {}: {reason}", target.name());
                failed += 1;
                rows.push((target.name(), "FAIL", reason));
            }
        }
    }
    println!();
    println!("== subsystem exercise summary ==");
    println!("{:<9} {:<6} detail", "subsystem", "result");
    for (name, verdict, detail) in &rows {
        println!("{:<9} {:<6} {}", name, verdict, detail);
    }
    let passed = rows.len() - failed;
    println!("{passed}/{} exercises passed", rows.len());
    if failed == 0 {
        0
    } else {
        1
    }
}

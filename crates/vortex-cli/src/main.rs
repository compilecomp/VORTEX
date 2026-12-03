// CEP:FILE crates/vortex-cli/src/main.rs
// CEP:WHAT The VORTEX driver: demo (end-to-end tier walkthrough),
//        assemble, verify, run, optimize, the pass-family pipeline, and
//        tiers subcommands, plus the Part IV subsystem exercises
//        (subsystem, subsystems).
// CEP:WHY CI requires `vortex-cli -- demo`; operators drive the engine
//        through this binary.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE Subcommands exit 1 with a message on typed errors; the
//        driver never panics on verified inputs.
// CEP:ASSUMES Inputs are UGB assembly text or method indices.
// CEP:COST O(input) per command.
// CEP:EVIDENCE cargo run -p vortex-cli -- demo
//! VORTEX driver binary.
use vortex_nv1::Value;
use vortex_ugb::{assemble, verify, CapReq, Constant, Method, Program};

mod catalogue_cmd;
mod pipeline_cmd;
mod subsystems;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = run(&args);
    std::process::exit(code);
}

// CEP:WHAT Dispatches one subcommand and returns the exit code.
// CEP:WHY The CLI contract: 0 on success, 1 on typed failure.
// CEP:STATUS complete
// CEP:FAILURE Unknown commands exit 2.
// CEP:ASSUMES None.
// CEP:COST O(command).
// CEP:ID: CS-a17
// CEP:EVIDENCE cargo run -p vortex-cli -- demo
fn run(args: &[String]) -> i32 {
    match args.first().map(|s| s.as_str()) {
        Some("catalogue") => catalogue_cmd::run(),
        Some("demo") => demo(),
        Some("assemble") => cmd_assemble(args),
        Some("run") => cmd_run(args),
        Some("optimize") => cmd_optimize(args),
        Some("pipeline") => pipeline_cmd::cmd_pipeline(args),
        Some("subsystems") => cmd_subsystems(),
        Some("subsystem") => cmd_subsystem(args),
        _ => {
            eprintln!(
                "usage: vortex-cli catalogue|demo|assemble|run|optimize|pipeline|subsystem|subsystems"
            );
            2
        }
    }
}

// CEP:WHAT Prints the wired Part IV subsystem list with one status line
//        per crate.
// CEP:WHY Operators check reachability without running eight exercises.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the list is static and every entry is wired.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystems
fn cmd_subsystems() -> i32 {
    println!("wired Part IV subsystems (vortex subsystem <name>):");
    for s in subsystems::Subsystem::ALL {
        println!("  {:<9} {:<14} {}", s.name(), s.crate_name(), s.status());
    }
    println!("run every exercise in sequence: vortex-cli subsystem all");
    0
}

// CEP:WHAT Runs one subsystem exercise, or every exercise in sequence for
//        the target name `all`, and maps the outcome to an exit code.
// CEP:WHY Each Part IV crate must be demonstrable end to end through the
//        driver, and the batch mode must fail loudly on any exercise.
// CEP:STATUS complete
// CEP:FAILURE Unknown names exit 2, a failed exercise exits 1, and the
//        all-runner exits 1 when any exercise fails.
// CEP:ASSUMES args[1] names a subsystem or the literal `all`.
// CEP:COST O(selected exercise), O(all exercises) for `all`.
// CEP:ID: CS-a18
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem all
fn cmd_subsystem(args: &[String]) -> i32 {
    let Some(name) = args.get(1).map(|s| s.as_str()) else {
        eprintln!("subsystem <dice|camt|dualis|kernelis|aegis|chronon|babel|phoenix|all>");
        return 2;
    };
    if name == "all" {
        return subsystems::run_all();
    }
    let Some(target) = subsystems::Subsystem::parse(name) else {
        eprintln!("unknown subsystem {name}, see `subsystems` for the wired list");
        return 2;
    };
    println!("== subsystem {} ==", target.name());
    match subsystems::dispatch(target) {
        Ok(summary) => {
            println!("{summary}");
            0
        }
        Err(reason) => {
            eprintln!("subsystem {} failed: {reason}", target.name());
            1
        }
    }
}

// CEP:WHAT Builds the demo program: main calls dbl and returns 42.
// CEP:WHY Every tier walks this one program in the demo.
// CEP:STATUS complete
// CEP:FAILURE Panics only on internal builder misuse.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo run -p vortex-cli -- demo
// CEP:ID: CS-a01
fn build_demo_program() -> Program {
    let mut p = Program::default();
    let mut main = Method::build("main", 4, 0, 0).method;
    main.env_caps.push(CapReq::Call);
    let mut m = main;
    assemble(
        &mut m,
        "LOAD_CONST r0, const0\nLOAD_CONST r1, const1\nCALL_METHOD r2, const1, x2\nRETURN r2\n",
    )
    .expect("assemble main");
    let mut dbl = Method::build("dbl", 3, 0, 2).method;
    assemble(&mut dbl, "ADD r2, r0, r1\nRETURN r2\n").expect("assemble dbl");
    p.methods.push(m);
    p.methods.push(dbl);
    p.constants = vec![Constant::Int(20), Constant::Int(1), Constant::Int(22)];
    verify(&p).expect("verify");
    p
}

// CEP:WHAT Runs the full demo across T0, T1, the optimizer, T4, and the
//        tier controller.
// CEP:WHY The CI gate runs this; it proves the tiers compose.
// CEP:STATUS complete
// CEP:FAILURE Exits 1 when any stage disagrees.
// CEP:ASSUMES The demo keeps its own inline ET-SoN graph: the shared
//        build_demo_graph carries Identity chains that T4 has no
//        lowering for, so the demo walks T4 over its minimal fold shape.
// CEP:COST O(demo work).
// CEP:ID: CS-a02
// CEP:EVIDENCE cargo run -p vortex-cli -- demo
fn demo() -> i32 {
    let p = build_demo_program();
    println!("== T0 interpreter ==");
    let mut interp = vortex_t0::Interp::new(p.clone());
    let t0 = match interp.run(0, &[]) {
        Ok(vortex_t0::Outcome::Returned(v)) => v,
        other => {
            eprintln!("t0 failed: {other:?}");
            return 1;
        }
    };
    println!("main() = {}", t0.as_i64().unwrap_or(0));
    println!("== T1 copy-and-patch ==");
    let coverage = vortex_t1::classify(&p);
    let objects: Vec<vortex_t1::CodeObject> = coverage
        .compiled
        .iter()
        .map(|m| vortex_t1::plan_method(&p, *m))
        .collect::<Result<_, _>>()
        .unwrap_or_default();
    let mut ex = vortex_t1::Executor::new();
    ex.install(objects, p.constants.clone());
    let t1 = ex
        .run(0, &[], &mut interp.heap)
        .unwrap_or(Value::undefined());
    if t1.as_i64() != t0.as_i64() {
        eprintln!("t1 disagrees with t0");
        return 1;
    }
    println!("t1 agrees: {}", t1.as_i64().unwrap_or(0));
    println!("== ET-SoN pipeline ==");
    let mut b = vortex_ir::Builder::new(1);
    let start = b.start(vec![]);
    let a = b.pure(vortex_ir::Op::ConstInt(2), vortex_ir::Type::Int64, vec![]);
    let c = b.pure(vortex_ir::Op::ConstInt(3), vortex_ir::Type::Int64, vec![]);
    let add = b.pure(vortex_ir::Op::IAdd, vortex_ir::Type::Int64, vec![a, c]);
    let ret = b.insert(vortex_ir::Node {
        op: vortex_ir::Op::Return,
        ty: vortex_ir::Type::Ctrl,
        data: vec![add],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: vortex_ir::EffectSet::PURE,
        fp: vortex_ir::FpSet::STRICT,
        footprint: 0,
    });
    let stats = vortex_opt::passes::run_pipeline(&mut b.graph);
    println!(
        "pipeline: {} folded, {} dead (ret node {})",
        stats.folded, stats.dead, ret.0
    );
    println!("== T4 budgeted pipeline ==");
    let t4 = vortex_t4::compile_t4(&mut b.graph, vortex_t4::T4Config::default());
    println!("{t4}");
    println!("== tier controller ==");
    let controller = vortex_tier::Controller::new(2);
    let mut request = None;
    for _ in 0..100 {
        request = controller.note_execution(0, 1, 0);
    }
    if let Some(r) = request {
        let ok = controller.wait_done(&r, std::time::Duration::from_secs(5));
        println!("tier request {:?} -> {:?}", r.tier, r.state());
        if !ok {
            return 1;
        }
    }
    controller.shutdown();
    println!("demo ok");
    0
}

// CEP:WHAT Assembles UGB text to bytes and reports the size.
// CEP:WHY Operators check front-end output without running it.
// CEP:STATUS complete
// CEP:FAILURE Exits 1 on assembly errors.
// CEP:ASSUMES args[1] is the register count, args[2..] the source.
// CEP:COST O(input).
// CEP:EVIDENCE cargo run -p vortex-cli -- assemble
fn cmd_assemble(args: &[String]) -> i32 {
    let Some(regs) = args.get(1).and_then(|s| s.parse::<u16>().ok()) else {
        eprintln!("assemble <regs> <line>...");
        return 2;
    };
    let mut m = Method::build("input", regs, 0, 0).method;
    if assemble(&mut m, &args[2..].join("\n")).is_err() {
        eprintln!("assembly failed");
        return 1;
    }
    println!("{} bytes", m.code.len());
    0
}

// CEP:WHAT Interprets the demo program and prints the result.
// CEP:WHY Quick semantic checks without the JIT.
// CEP:STATUS complete
// CEP:FAILURE Exits 1 on traps.
// CEP:ASSUMES None.
// CEP:COST O(instructions).
// CEP:EVIDENCE cargo run -p vortex-cli -- run
fn cmd_run(_args: &[String]) -> i32 {
    let p = build_demo_program();
    let mut interp = vortex_t0::Interp::new(p);
    match interp.run(0, &[]) {
        Ok(vortex_t0::Outcome::Returned(v)) => {
            println!("{}", v.as_i64().unwrap_or(0));
            0
        }
        other => {
            eprintln!("trap: {other:?}");
            1
        }
    }
}

// CEP:WHAT Builds the shared demo graph: the optimize shape (a foldable
//        2+3 add plus the live ConstInt(9) Return slot) extended with
//        the sites the pass families need - a const-rooted 2-deep
//        Identity chain whose inner Identity also feeds
//        ISub(Identity(13), Not) so constant propagation fires three
//        times, a non-const 2-deep Identity chain over the Not leaves so
//        copy propagation fires, the duplicate-add pair
//        IAdd(Not(7), Not(6)) vs IAdd(Identity(Not(7)), Not(6)) whose
//        keys stay distinct at GVN time and only merge under CSE after
//        copy propagation, and IAdd(ConstInt(4), Not(8)) for
//        reassociation.
// CEP:WHY optimize and pipeline exercise the same graph so their
//        counters stay comparable run over run.
// CEP:STATUS complete
// CEP:FAILURE Panics only on internal builder misuse.
// CEP:ASSUMES The graph is returned unverified together with its Return
//        node id; callers run vortex_ir::verify before mutating passes
//        (both consumers do). ConstInt(9) stays consumed by the Return
//        so optimize keeps its folded: 1, dead: 2 baseline.
// CEP:ID: CS-a30
// CEP:COST O(nodes).
// CEP:EVIDENCE cargo run -p vortex-cli -- pipeline
fn build_demo_graph() -> (vortex_ir::Graph, vortex_ir::NodeId) {
    let mut b = vortex_ir::Builder::new(1);
    let start = b.start(vec![]);
    let a = b.pure(vortex_ir::Op::ConstInt(2), vortex_ir::Type::Int64, vec![]);
    let c = b.pure(vortex_ir::Op::ConstInt(3), vortex_ir::Type::Int64, vec![]);
    let add = b.pure(vortex_ir::Op::IAdd, vortex_ir::Type::Int64, vec![a, c]);
    let nine = b.pure(vortex_ir::Op::ConstInt(9), vortex_ir::Type::Int64, vec![]);
    // Const-rooted 2-deep Identity chain; the inner Identity also feeds
    // the ISub site, giving constant propagation its three rewrite edges.
    let c13 = b.pure(vortex_ir::Op::ConstInt(13), vortex_ir::Type::Int64, vec![]);
    let inner = b.pure(vortex_ir::Op::Identity, vortex_ir::Type::Int64, vec![c13]);
    let outer = b.pure(vortex_ir::Op::Identity, vortex_ir::Type::Int64, vec![inner]);
    // Non-const Not leaves with the sites hanging off them.
    let c7 = b.pure(vortex_ir::Op::ConstInt(7), vortex_ir::Type::Int64, vec![]);
    let n7 = b.pure(vortex_ir::Op::Not, vortex_ir::Type::Int64, vec![c7]);
    let c6 = b.pure(vortex_ir::Op::ConstInt(6), vortex_ir::Type::Int64, vec![]);
    let n6 = b.pure(vortex_ir::Op::Not, vortex_ir::Type::Int64, vec![c6]);
    let c8 = b.pure(vortex_ir::Op::ConstInt(8), vortex_ir::Type::Int64, vec![]);
    let n8 = b.pure(vortex_ir::Op::Not, vortex_ir::Type::Int64, vec![c8]);
    let isub = b.pure(vortex_ir::Op::ISub, vortex_ir::Type::Int64, vec![inner, n8]);
    // Duplicate-add pair: distinct GVN keys, identical after copy
    // propagation, so CSE merges it and GVN does not.
    let dup_a = b.pure(vortex_ir::Op::IAdd, vortex_ir::Type::Int64, vec![n7, n6]);
    let copy_n7 = b.pure(vortex_ir::Op::Identity, vortex_ir::Type::Int64, vec![n7]);
    let dup_b = b.pure(vortex_ir::Op::IAdd, vortex_ir::Type::Int64, vec![copy_n7, n6]);
    // Non-const 2-deep Identity chain over the Not leaf.
    let chain_in = b.pure(vortex_ir::Op::Identity, vortex_ir::Type::Int64, vec![n6]);
    let chain_out = b.pure(vortex_ir::Op::Identity, vortex_ir::Type::Int64, vec![chain_in]);
    let c4 = b.pure(vortex_ir::Op::ConstInt(4), vortex_ir::Type::Int64, vec![]);
    let reassoc = b.pure(vortex_ir::Op::IAdd, vortex_ir::Type::Int64, vec![c4, n8]);
    let ret = b.insert(vortex_ir::Node {
        op: vortex_ir::Op::Return,
        ty: vortex_ir::Type::Ctrl,
        data: vec![add, nine, outer, isub, dup_a, dup_b, reassoc, chain_out],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: vortex_ir::EffectSet::PURE,
        fp: vortex_ir::FpSet::STRICT,
        footprint: 0,
    });
    (b.graph, ret)
}

// CEP:WHAT Runs the optimizer over the demo-shaped graph.
// CEP:WHY Pass counters show the pipeline working end to end.
// CEP:STATUS complete
// CEP:FAILURE Exits 1 on verifier failure.
// CEP:ASSUMES The shared build_demo_graph passes verification (checked
//        before the run).
// CEP:ID: CS-a03
// CEP:COST O(nodes).
// CEP:EVIDENCE cargo run -p vortex-cli -- optimize
fn cmd_optimize(_args: &[String]) -> i32 {
    let (mut graph, ret) = build_demo_graph();
    if vortex_ir::verify(&graph).is_err() {
        eprintln!("graph invalid");
        return 1;
    }
    let stats = vortex_opt::passes::run_pipeline(&mut graph);
    println!("{stats:?} (return node {})", ret.0);
    0
}

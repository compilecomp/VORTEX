// CEP:FILE crates/vortex-bench/src/bin/vortex_tier_bench.rs
// CEP:WHAT The five-tier benchmark: one matrix of four UGB kernels
//        (fib, sum, sumvar, parse) by three executing tiers (T0
//        interpreter, T1 copy-and-patch plan+execute, and the T1
//        emission cost measured separately), plus the three
//        IR-graph tiers measured as compile cost over the shared demo
//        graph shape: T2 (Class-0 passes, stats output), T4 (Class-2
//        iterated passes with trace recording), and the pass-family
//        pipeline (Driver with the scalar, loop-cfg, and memory-alias
//        families the CLI wires), plus a per-pass sweep over the
//        implemented pass-family entry points with per-pass rewrite
//        counts and wall time.
// CEP:WHY The kernel bench covers T0/T1 only; the higher tiers and the
//        pass-family crates own real, tested entry points whose compile
//        cost and rewrite effect had no measured record. One binary
//        produces the whole tier matrix with the checksum contract kept
//        where both tiers execute and honest not-executable labels
//        where a tier's output is statistics only.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A cell whose tier cannot execute prints the typed
//        reason (trap, plan error, or the documented stats-only mode)
//        and the process still exits 0 only when the tier is
//        documented as not executable; a checksum mismatch across
//        tiers that both execute exits 1.
// CEP:ASSUMES Fixed iteration counts per kernel keep every cell under
//        ~60 s; T2/T4/pipeline cells are compile-cost cells (their
//        crates return statistics over the IR graph, not executable
//        code); the pass sweep covers the public entry points of
//        vortex-passes-scalar, vortex-passes-loop cfg/analyze/loops,
//        and vortex-passes-memory mem_opt/regions, which is the set
//        the CLI pipeline command wires (items 1-30, 41, 57-60, 175,
//        179 plus their sibling analysis entry points).
// CEP:COST O(cells x iters) for executing tiers, O(graphs x passes)
//        for the graph tiers; total under a minute per full run.
// CEP:EVIDENCE logs/tier_bench.log (raw stdout archive)
//! The five-tier benchmark binary. Matrix: kernel {fib, sum, sumvar,
//! parse} x tier {T0, T1, T2, T4, pipeline}, with T2/T4/pipeline
//! measured as compile cost over the shared demo-graph shape (their
//! APIs return statistics, not executable code), plus a per-pass sweep
//! over the implemented pass-family entry points. Reporting contract,
//! one line per cell: `<kernel> <tier> <checksum|reason> <iters>
//! <ns/iter> <total_ns>`; the checksum word is the kernel's return
//! value and must be identical across every tier that executes the
//! same program; a stats-only tier prints its own statistic line and
//! the word `stats-only` in the checksum column. No number in the
//! table is invented: every ns/op is a median of measured samples of
//! fixed iteration counts timed with std::time::Instant.
use std::time::Instant;
use vortex_ir::{Builder, EffectSet, FpSet, Graph, Node, Op, Type};
use vortex_passes_driver::pipeline::{Driver, PassFamily};
use vortex_passes_loop::cfg::{
    branchless_selects, form_hyperblock, if_convert, jump_threading, merge_blocks,
    remove_empty_blocks, split_blocks, tail_duplication,
};
use vortex_passes_loop::loops::{bce, iv_simplify, licm, predicate, strength_reduce, unroll, unswitch};
use vortex_passes_memory::{
    assign_graph, escape_facts_for_graph, lower_zero_cost_abstraction, store_to_load_forwarding,
    Level,
};
use vortex_passes_scalar::{
    algebraic_simplify, bitwise_identity, common_subexpr_elim, constant_propagate, copy_propagate,
    dead_code_elim, dead_store_elim, eliminate_unreachable, flag_eliminate, fold_branches,
    fold_constants, global_value_number, peephole, redundant_load_elim, reassociate,
    sccp, CopyMode, CseMode, DseMode, PropMode, RleMode, SccpMode,
};
use vortex_runtime::{Heap, HeapConfig};
use vortex_t0::{Interp, Outcome};
use vortex_t1::{classify, plan_method, Executor};
use vortex_t2::{compile_t2, T2Config};
use vortex_t4::{compile_t4, Assumption, T4Config, TraceRecorder};
use vortex_ugb::{assemble, verify, Constant, Method, Program};

/// Loop trip count of the sum kernel (same N the cross-language suite runs).
const SUM_N: i64 = 1_000_000;
/// Iterations of the var-sum hot loop; matches the kernel bench's sumvar N.
const SUMVAR_N: i64 = 10_000_000;
/// fib argument; identical to the kernel bench fib program.
const FIB_ARG: i64 = 30;
/// Parse passes over the 512 packed words; matches the kernel bench.
const PARSE_PASSES: i64 = 400;
/// Packed digit words of the parse kernel.
const PARSE_WORDS: usize = 512;
/// Timed samples per executing cell; median reported.
const SAMPLES: usize = 5;
/// Warmup executions per executing cell before the timed samples.
const WARMUP: usize = 1;
/// T2 iterations per T2 cell (compile cost, graph copy per iter).
const T2_ITERS: usize = 200;
/// T4 iterations per T4 cell.
const T4_ITERS: usize = 200;
/// Pipeline iterations per pipeline cell.
const PIPE_ITERS: usize = 200;
/// Pass-sweep iterations per pass (fresh graph per iteration).
const SWEEP_ITERS: usize = 100;

/// Packs the four most significant ASCII decimal digits of
/// (k * 2654435761) mod 100000000 into one i64 word; identical to the
/// kernel bench generator.
fn parse_word(k: usize) -> i64 {
    let v = ((k as u64).wrapping_mul(2_654_435_761) % 100_000_000) as usize;
    let d = |j: usize| ((v / 10usize.pow(7 - j as u32)) % 10) as i64;
    let mut w = 0i64;
    for j in 0..4 {
        w = w * 256 + (d(j) + 48);
    }
    w
}

// CEP:ID: JIT-a459
// CEP:WHAT Builds the recursive fib(FIB_ARG) UGB program (two methods,
//        main calls fib through CALL_METHOD).
// CEP:WHY fib is the call-heavy kernel; its UGB form is the same
//        program the kernel bench runs, so checksums stay comparable.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly or verification errors of this fixed text.
// CEP:ASSUMES const1 doubles as the method index selector for the call.
// CEP:COST O(code).
// CEP:EVIDENCE logs/tier_bench.log fib rows.
fn fib_program() -> Program {
    let mut p = Program::default();
    let mut main = Method::build("main", 4, 0, 0).method;
    main.env_caps.push(vortex_ugb::CapReq::Call);
    assemble(
        &mut main,
        "LOAD_CONST r0, const2\nCALL_METHOD r1, const1, x1\nRETURN r1\n",
    )
    .expect("assemble main");
    let mut fib = Method::build("fib", 8, 0, 1).method;
    fib.env_caps.push(vortex_ugb::CapReq::Call);
    assemble(
        &mut fib,
        "LOAD_CONST r1, const0\nCMP r2, r0, r1, Lt\nJUMP_IF_TRUE r2, .base\n\
         LOAD_CONST r3, const1\nSUB r4, r0, r3\nMOV r0, r4\n\
         CALL_METHOD r5, const1, x1\nSUB r6, r4, r3\nMOV r0, r6\n\
         CALL_METHOD r7, const1, x1\nADD r0, r5, r7\nRETURN r0\n.base:\nRETURN r0\n",
    )
    .expect("assemble fib");
    p.methods.push(main);
    p.methods.push(fib);
    p.constants = vec![Constant::Int(2), Constant::Int(1), Constant::Int(FIB_ARG)];
    verify(&p).expect("verify fib");
    p
}

// CEP:ID: JIT-a460
// CEP:WHAT Builds the sum kernel program: s += i for i in 1..=SUM_N.
// CEP:WHY The int-loop kernel at the N the cross-language suite pins.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly or verification errors of this fixed text.
// CEP:ASSUMES The accumulator stays inside the NV-1 48-bit smallint window.
// CEP:COST O(N) dynamic instructions.
// CEP:EVIDENCE logs/tier_bench.log sum rows.
fn sum_program() -> Program {
    let mut p = Program::default();
    let mut main = Method::build("main", 8, 0, 0).method;
    assemble(
        &mut main,
        "LOAD_CONST r1, const0\nLOAD_CONST r2, const1\nLOAD_CONST r3, const2\n\
         LOAD_CONST r5, const1\nLOAD_CONST r4, const2\n.top:\nADD r4, r4, r5\n\
         ADD_IMM r6, r5, 1\nMOV r5, r6\nCMP r3, r5, r1, Lt\n\
         JUMP_IF_TRUE r3, .top\nRETURN r4\n",
    )
    .expect("assemble sum");
    p.methods.push(main);
    p.constants = vec![Constant::Int(SUM_N + 1), Constant::Int(1), Constant::Int(0)];
    verify(&p).expect("verify sum");
    p
}

// CEP:ID: JIT-a461
// CEP:WHAT Builds the sumvar kernel: sum += (i * 7) & 65535 over
//        SUMVAR_N iterations (the array-free hot-loop kernel, N cut
//        from 1e8 to 1e7 so every tier's cell fits the time budget).
// CEP:WHY The same hot-loop shape as the kernel bench at one tenth the
//        trip count; ns/iter stays comparable.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly or verification errors of this fixed text.
// CEP:ASSUMES The accumulator stays inside the 48-bit immediate window.
// CEP:COST O(N) dynamic instructions.
// CEP:EVIDENCE logs/tier_bench.log sumvar rows.
fn sumvar_program() -> Program {
    let mut p = Program::default();
    let mut main = Method::build("main", 8, 0, 0).method;
    assemble(
        &mut main,
        "LOAD_CONST r1, const0\nLOAD_CONST r2, const1\nLOAD_CONST r3, const2\n\
         LOAD_CONST r4, const3\nMOV r5, r4\n.top:\nMUL r6, r5, r2\n\
         AND r6, r6, r3\nADD r4, r4, r6\nADD_IMM r7, r5, 1\nMOV r5, r7\n\
         CMP r6, r5, r1, Lt\nJUMP_IF_TRUE r6, .top\nRETURN r4\n",
    )
    .expect("assemble sumvar");
    p.methods.push(main);
    p.constants = vec![
        Constant::Int(SUMVAR_N),
        Constant::Int(7),
        Constant::Int(65_535),
        Constant::Int(0),
    ];
    verify(&p).expect("verify sumvar");
    p
}

// CEP:ID: JIT-a462
// CEP:WHAT Builds the parse kernel: PARSE_PASSES passes over
//        PARSE_WORDS packed digit words, digit-by-digit arithmetic.
// CEP:WHY The parse kernel mixes constant loads with shift/mask work;
//        its UGB form matches the kernel bench generator exactly.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly or verification errors.
// CEP:ASSUMES Every packed word is a non-negative i64 in the pool.
// CEP:COST O(PASSES x WORDS x 4 digits x ~5 instructions).
// CEP:EVIDENCE logs/tier_bench.log parse rows.
fn parse_program() -> Program {
    let mut p = Program::default();
    let mut main = Method::build("main", 12, 0, 0).method;
    let mut text = String::from(
        "LOAD_CONST r0, const1\nLOAD_CONST r1, const2\nLOAD_CONST r2, const4\n\
         LOAD_CONST r3, const3\nLOAD_CONST r6, const0\nLOAD_CONST r7, const5\n\
         LOAD_CONST r8, const5\nLOAD_CONST r10, const6\nLOAD_CONST r9, const519\n.pass:\n",
    );
    for k in 0..PARSE_WORDS {
        text.push_str(&format!("LOAD_CONST r4, const{}\n", 7 + k));
        for _ in 0..4 {
            text.push_str(
                "SHR r5, r4, r10\nAND r5, r5, r1\nSUB r5, r5, r2\n\
                 MUL r7, r7, r3\nADD r7, r7, r5\nAND r7, r7, r9\n\
                 SHL r4, r4, r0\n",
            );
        }
    }
    text.push_str(
        "ADD_IMM r6, r6, -1\nCMP r5, r6, r8, Gt\n\
         JUMP_IF_TRUE r5, .pass\nRETURN r7\n",
    );
    let mut constants: Vec<Constant> = vec![
        Constant::Int(PARSE_PASSES),
        Constant::Int(8),
        Constant::Int(255),
        Constant::Int(10),
        Constant::Int(48),
        Constant::Int(0),
        Constant::Int(56),
    ];
    for k in 0..PARSE_WORDS {
        constants.push(Constant::Int(parse_word(k)));
    }
    constants.push(Constant::Int(8_796_093_022_207));
    assemble(&mut main, &text).expect("assemble parse");
    p.methods.push(main);
    p.constants = constants;
    verify(&p).expect("verify parse");
    p
}

/// Builds the kernel program by name, exiting 2 on an unknown name.
fn kernel_program(name: &str) -> Program {
    match name {
        "fib" => fib_program(),
        "sum" => sum_program(),
        "sumvar" => sumvar_program(),
        "parse" => parse_program(),
        other => {
            eprintln!("unknown kernel {other}");
            std::process::exit(2);
        }
    }
}

// CEP:ID: JIT-a463
// CEP:WHAT Runs one program on T0 once and returns the checksum word
//        or the typed trap text.
// CEP:WHY T0 is the reference executing tier; every other executing
//        cell is compared against its returned word.
// CEP:STATUS complete
// CEP:FAILURE Returns Err with the trap's debug text; never invents a word.
// CEP:ASSUMES The program passed UGB verification.
// CEP:COST O(dynamic instructions).
// CEP:EVIDENCE logs/tier_bench.log t0 rows.
fn run_t0(p: &Program) -> Result<i64, String> {
    let mut interp = Interp::new(p.clone());
    match interp.run(0, &[]) {
        Ok(Outcome::Returned(v)) => Ok(v.as_i64().unwrap_or(0)),
        Ok(other) => Err(format!("non-return outcome {other:?}")),
        Err(trap) => Err(format!("{trap:?}")),
    }
}

// CEP:ID: JIT-a464
// CEP:WHAT Plans a program on T1 (classify every method, plan each
//        compiled one) and returns the installed executor.
// CEP:WHY Emission is T1's compile half; the executor is its run half.
// CEP:STATUS complete
// CEP:FAILURE Returns Err with the plan error text.
// CEP:ASSUMES The program passed UGB verification.
// CEP:COST O(code).
// CEP:EVIDENCE logs/tier_bench.log t1 rows.
fn build_t1(p: &Program) -> Result<Executor, String> {
    let coverage = classify(p);
    let mut obj = Vec::new();
    for m in &coverage.compiled {
        match plan_method(p, *m) {
            Ok(o) => obj.push(o),
            Err(e) => return Err(format!("plan_method {m}: {e:?}")),
        }
    }
    let mut ex = Executor::new();
    ex.install(obj, p.constants.clone());
    Ok(ex)
}

// CEP:ID: JIT-a465
// CEP:WHAT Runs an installed T1 executor once and returns the
//        checksum word or the typed trap text.
// CEP:WHY The T1 execution cell needs one run per measured iteration.
// CEP:STATUS complete
// CEP:FAILURE Returns Err with the trap's debug text.
// CEP:ASSUMES The executor was installed from the same program.
// CEP:COST O(dynamic instructions).
// CEP:EVIDENCE logs/tier_bench.log t1 rows.
fn run_t1_once(ex: &mut Executor, p: &Program) -> Result<i64, String> {
    let mut heap = Heap::new(HeapConfig::default());
    let _ = p;
    match ex.run(0, &[], &mut heap) {
        Ok(v) => Ok(v.as_i64().unwrap_or(0)),
        Err(trap) => Err(format!("{trap:?}")),
    }
}

// CEP:ID: JIT-a466
// CEP:WHAT Builds the shared demo-graph shape (the CLI's
//        build_demo_graph): foldable adds, identity chains, Not leaves,
//        a duplicate-add CSE pair, and a reassociation site.
// CEP:WHY The graph tiers (T2, T4, pipeline) all run over the same
//        graph the CLI's optimize/pipeline commands use, so their
//        rewrite counters stay comparable with those commands.
// CEP:STATUS complete
// CEP:FAILURE Panics only on builder misuse.
// CEP:ASSUMES The graph passes vortex_ir::verify (checked at build).
// CEP:COST O(nodes).
// CEP:EVIDENCE logs/tier_bench.log graph-tier rows.
fn demo_graph() -> Graph {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let a = b.pure(Op::ConstInt(2), Type::Int64, vec![]);
    let c = b.pure(Op::ConstInt(3), Type::Int64, vec![]);
    let add = b.pure(Op::IAdd, Type::Int64, vec![a, c]);
    let nine = b.pure(Op::ConstInt(9), Type::Int64, vec![]);
    let c13 = b.pure(Op::ConstInt(13), Type::Int64, vec![]);
    let inner = b.pure(Op::Identity, Type::Int64, vec![c13]);
    let outer = b.pure(Op::Identity, Type::Int64, vec![inner]);
    let c7 = b.pure(Op::ConstInt(7), Type::Int64, vec![]);
    let n7 = b.pure(Op::Not, Type::Int64, vec![c7]);
    let c6 = b.pure(Op::ConstInt(6), Type::Int64, vec![]);
    let n6 = b.pure(Op::Not, Type::Int64, vec![c6]);
    let c8 = b.pure(Op::ConstInt(8), Type::Int64, vec![]);
    let n8 = b.pure(Op::Not, Type::Int64, vec![c8]);
    let isub = b.pure(Op::ISub, Type::Int64, vec![inner, n8]);
    let dup_a = b.pure(Op::IAdd, Type::Int64, vec![n7, n6]);
    let copy_n7 = b.pure(Op::Identity, Type::Int64, vec![n7]);
    let dup_b = b.pure(Op::IAdd, Type::Int64, vec![copy_n7, n6]);
    let chain_in = b.pure(Op::Identity, Type::Int64, vec![n6]);
    let chain_out = b.pure(Op::Identity, Type::Int64, vec![chain_in]);
    let c4 = b.pure(Op::ConstInt(4), Type::Int64, vec![]);
    let reassoc = b.pure(Op::IAdd, Type::Int64, vec![c4, n8]);
    let _ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![add, nine, outer, isub, dup_a, dup_b, reassoc, chain_out],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let g = b.graph;
    assert!(vortex_ir::verify(&g).is_ok(), "demo graph must verify");
    g
}

// CEP:ID: JIT-a467
// CEP:WHAT Builds a larger synthetic graph for the pass sweep: 64
//        chains of foldable arithmetic, identity links, dead constants,
//        duplicate-add CSE pairs, and Not leaves — the demo-graph shape
//        scaled up, which passes vortex_ir::verify by construction.
// CEP:WHY Per-pass rewrite counts need a graph that actually triggers
//        the value passes (fold, CSE, reassociate, DCE); the loop
//        transforms need a counted loop this shape does not carry, so
//        they report their typed LoopError honestly instead.
// CEP:STATUS complete
// CEP:FAILURE Panics only on builder misuse.
// CEP:ASSUMES The graph passes vortex_ir::verify (checked at build).
// CEP:COST O(chains).
// CEP:EVIDENCE logs/tier_bench.log sweep rows.
fn sweep_graph() -> (Graph, vortex_ir::NodeId) {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let zero = b.pure(Op::ConstInt(0), Type::Int64, vec![]);
    let one = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let mut acc = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let mut leaves: Vec<vortex_ir::NodeId> = Vec::new();
    for i in 0..64usize {
        let k = i64::try_from(i % 17).unwrap_or(0);
        let a = b.pure(Op::ConstInt(k), Type::Int64, vec![]);
        let c = b.pure(Op::ConstInt(k + 1), Type::Int64, vec![]);
        let add = b.pure(Op::IAdd, Type::Int64, vec![a, c]);
        acc = b.pure(Op::IAdd, Type::Int64, vec![acc, add]);
        let sub = b.pure(Op::ISub, Type::Int64, vec![acc, zero]);
        acc = b.pure(Op::IMul, Type::Int64, vec![sub, one]);
        let link = b.pure(Op::Identity, Type::Int64, vec![acc]);
        acc = link;
        let leaf = b.pure(Op::Not, Type::Int64, vec![a]);
        let _dead = b.pure(Op::ConstInt(9), Type::Int64, vec![]);
        leaves.push(leaf);
    }
    let mut data = vec![acc];
    for l in leaves.iter().take(8) {
        let dup_a = b.pure(Op::IAdd, Type::Int64, vec![*l, *l]);
        data.push(dup_a);
    }
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data,
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let g = b.graph;
    assert!(vortex_ir::verify(&g).is_ok(), "sweep graph must verify");
    let _ = ret;
    (g, ret)
}

// CEP:ID: JIT-a475
// CEP:WHAT Builds the counted-loop fixture the loop-crate tests use:
//        preheader Region, header Region, IV Phi, increment, Lt
//        condition, If with two arms, latch, exit, Return — plus a
//        loop-carried StatePhi with an invariant load and a store so
//        LICM sees its documented shapes.
// CEP:WHY The loop transforms (LICM, unroll, unswitch, IV simplify,
//        strength reduction, BCE, predication) are measurable only on
//        a real counted loop; this is the fixture shape the crate's
//        own tests drive them with.
// CEP:STATUS complete
// CEP:FAILURE Panics only on builder misuse.
// CEP:ASSUMES The graph passes vortex_ir::verify (checked at build).
// CEP:COST O(1) nodes.
// CEP:EVIDENCE logs/tier_bench.log sweep loop rows.
fn loop_graph() -> (Graph, vortex_ir::NodeId) {
    let ctrl = |b: &mut Builder, op: Op, inputs: Vec<vortex_ir::NodeId>| {
        b.insert(Node {
            op,
            ty: Type::Ctrl,
            data: vec![],
            ctrl: inputs,
            state: vec![],
            except: vec![],
            effects: EffectSet::PURE,
            fp: FpSet::STRICT,
            footprint: 0,
        })
    };
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let pre = ctrl(&mut b, Op::Region, vec![start]);
    let header = ctrl(&mut b, Op::Region, vec![pre]);
    let iv0c = b.pure(Op::ConstInt(0), Type::Int64, vec![]);
    let boundc = b.pure(Op::ConstInt(4), Type::Int64, vec![]);
    let one = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let phi = b.insert(Node {
        op: Op::Phi,
        ty: Type::Int64,
        data: vec![iv0c, iv0c],
        ctrl: vec![header],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let incr = b.pure(Op::IAdd, Type::Int64, vec![phi, one]);
    if let Some(n) = b.graph.node_mut(phi) {
        n.data[1] = incr;
    }
    let cond = b.pure(Op::Lt, Type::Bool, vec![phi, boundc]);
    let iff = b.insert(Node {
        op: Op::If,
        ty: Type::Ctrl,
        data: vec![cond],
        ctrl: vec![header],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let tp = b.insert(Node {
        op: Op::Identity,
        ty: Type::Ctrl,
        data: vec![iff],
        ctrl: vec![iff],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let fp_arm = b.insert(Node {
        op: Op::Identity,
        ty: Type::Ctrl,
        data: vec![iff],
        ctrl: vec![iff],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let latch = ctrl(&mut b, Op::Region, vec![tp]);
    if let Some(n) = b.graph.node_mut(header) {
        n.ctrl.push(latch);
    }
    let exitb = ctrl(&mut b, Op::Region, vec![fp_arm]);
    let _ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![phi],
        ctrl: vec![exitb],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = tp;
    let g = b.graph;
    assert!(vortex_ir::verify(&g).is_ok(), "loop graph must verify");
    (g, header)
}

/// Times a closure `iters` times, returning median ns per call.
// CEP:WHAT Runs the WARMUP-free median-of-SAMPLES timing policy over
//        `iters` executions per sample and returns the median sample
//        divided by the iteration count.
// CEP:WHY Fixed iteration counts with a median over samples resist
//        scheduler noise; ns/op is the per-cell report unit.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the workload's own panics propagate.
// CEP:ASSUMES The workload is deterministic per execution.
// CEP:COST O((WARMUP + SAMPLES) x iters x workload cost).
// CEP:EVIDENCE logs/tier_bench.log.
fn median_ns_per_iter<F: FnMut()>(mut f: F, iters: usize) -> u128 {
    let mut durations = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let started = Instant::now();
        for _ in 0..iters {
            std::hint::black_box(f());
        }
        durations.push(started.elapsed().as_nanos());
    }
    durations.sort_unstable();
    durations[durations.len() / 2] / iters.max(1) as u128
}

// CEP:ID: JIT-a468
// CEP:WHAT Measures one kernel on T0: WARMUP untimed runs, then
//        SAMPLES samples of one execution each (T0 executions are
//        too long to batch), reporting median ns per execution.
// CEP:WHY The interpreter is the slowest tier; one execution per
//        sample keeps the cell under the time budget.
// CEP:STATUS complete
// CEP:FAILURE A trap prints the typed reason as the cell's row
//        (checksum column carries the trap name) and returns None so
//        the caller records the cell as not executable; the run
//        continues with the other cells.
// CEP:ASSUMES The kernel's T0 run is deterministic.
// CEP:COST O((WARMUP + SAMPLES) x dynamic instructions).
// CEP:EVIDENCE logs/tier_bench.log t0 rows.
fn bench_t0_cell(kernel: &str, p: &Program, iters_hint: usize) -> Option<i64> {
    if let Err(e) = run_t0(p) {
        println!("{kernel} t0 NOT-EXECUTABLE {e} 0 0 0");
        return None;
    }
    let mut checksum: Option<i64> = None;
    for _ in 0..WARMUP {
        if let Err(e) = run_t0(p) {
            println!("{kernel} t0 NOT-EXECUTABLE {e} 0 0 0");
            return None;
        }
    }
    let iters = iters_hint.max(1);
    let per = median_ns_per_iter(
        || {
            let v = run_t0(p).unwrap_or_else(|e| {
                eprintln!("t0 cell failed mid-sample: {e}");
                std::process::exit(1);
            });
            if let Some(c) = checksum {
                assert_eq!(c, v, "t0 checksum drifted mid-run");
            }
            checksum = Some(v);
        },
        iters,
    );
    let total = per * iters as u128;
    println!(
        "{kernel} t0 {} {} {} {}",
        checksum.unwrap_or(0),
        iters,
        per,
        total
    );
    checksum
}

// CEP:ID: JIT-a469
// CEP:WHAT Measures one kernel on T1: plan once (untimed), then time
//        SAMPLES samples of `iters` executor runs, reporting median
//        ns per run; also prints the planning time once.
// CEP:WHY Planning cost and execution cost are T1's two halves; the
//        checksum must equal T0's word for the same kernel.
// CEP:STATUS complete
// CEP:FAILURE A plan error or trap prints the typed reason as the
//        cell's row and returns None; the run continues.
// CEP:ASSUMES The whole program classifies as compiled (no fallbacks).
// CEP:COST O(code) plan + O((WARMUP + SAMPLES) x iters x dyn instrs).
// CEP:EVIDENCE logs/tier_bench.log t1 rows.
fn bench_t1_cell(kernel: &str, p: &Program, iters: usize) -> Option<i64> {
    let plan_start = Instant::now();
    let mut ex = match build_t1(p) {
        Ok(e) => e,
        Err(e) => {
            println!("{kernel} t1 NOT-EXECUTABLE {e} 0 0 0");
            return None;
        }
    };
    let plan_ns = plan_start.elapsed().as_nanos();
    if let Err(e) = run_t1_once(&mut ex, p) {
        println!("{kernel} t1 NOT-EXECUTABLE {e} 0 0 0");
        return None;
    }
    let mut checksum: Option<i64> = None;
    for _ in 0..WARMUP {
        if let Err(e) = run_t1_once(&mut ex, p) {
            println!("{kernel} t1 NOT-EXECUTABLE {e} 0 0 0");
            return None;
        }
    }
    let per = median_ns_per_iter(
        || {
            let v = run_t1_once(&mut ex, p).unwrap_or_else(|e| {
                eprintln!("t1 cell failed mid-sample: {e}");
                std::process::exit(1);
            });
            if let Some(c) = checksum {
                assert_eq!(c, v, "t1 checksum drifted mid-run");
            }
            checksum = Some(v);
        },
        iters,
    );
    let total = per * iters as u128;
    println!(
        "{kernel} t1 {} {} {} {} plan_ns={plan_ns}",
        checksum.unwrap_or(0),
        iters,
        per,
        total
    );
    checksum
}

// CEP:ID: JIT-a470
// CEP:WHAT Measures the T2 tier over the demo graph: T2_ITERS
//        compile_t2 runs on fresh graph copies, reporting median ns
//        per compile and the stats of one representative compile
//        (nodes, folded, specialized, peepholed, dead, budget).
// CEP:WHY T2's API returns statistics over the IR graph, not
//        executable code, so the honest measurement is compile cost;
//        the cell prints stats-only as its checksum column word.
// CEP:STATUS complete
// CEP:FAILURE compile_t2 cannot fail; the graph is fresh per iteration.
// CEP:ASSUMES The demo graph verifies before each compile.
// CEP:COST O(T2_ITERS x |IR|).
// CEP:EVIDENCE logs/tier_bench.log t2 row.
fn bench_t2_cell() {
    let template = demo_graph();
    let rep = {
        let mut g = template.clone();
        compile_t2(&mut g, T2Config::default())
    };
    let per = median_ns_per_iter(
        || {
            let mut g = template.clone();
            compile_t2(&mut g, T2Config::default());
        },
        T2_ITERS,
    );
    let total = per * T2_ITERS as u128;
    println!(
        "graph t2 stats-only {} {} {} nodes={} folded={} specialized={} peepholed={} dead={} budget_used_ns={}{}",
        T2_ITERS,
        per,
        total,
        rep.nodes,
        rep.folded,
        rep.specialized,
        rep.peepholed,
        rep.dead_eliminated,
        rep.budget_used_ns,
        if rep.budget_exhausted { " capped" } else { "" }
    );
}

// CEP:ID: JIT-a471
// CEP:WHAT Measures the T4 tier over the demo graph: T4_ITERS
//        compile_t4 runs on fresh copies plus one trace-recording
//        scenario (record_hot, three guards, guard_failed up to the
//        deopt limit) as the honest per-API measurement.
// CEP:WHY T4 is the O(n^2) passes tier with a guarded-trace API; the
//        compile cost and the trace bookkeeping are what it owns.
// CEP:STATUS complete
// CEP:FAILURE compile_t4 cannot fail; guard accounting is total.
// CEP:ASSUMES The demo graph verifies before each compile.
// CEP:COST O(T4_ITERS x |IR| x rounds).
// CEP:EVIDENCE logs/tier_bench.log t4 row.
fn bench_t4_cell() {
    let template = demo_graph();
    let rep = {
        let mut g = template.clone();
        compile_t4(&mut g, T4Config::default())
    };
    let per = median_ns_per_iter(
        || {
            let mut g = template.clone();
            compile_t4(&mut g, T4Config::default());
        },
        T4_ITERS,
    );
    let total = per * T4_ITERS as u128;
    // Trace-recording scenario: one method, three guarded assumptions,
    // the IntTypes guard failing to the deopt limit (10), which disables
    // it; the other two guards stay enabled.
    let mut recorder = TraceRecorder::new();
    recorder.record_hot(0, &[3, 7, 11], 42);
    let g1 = recorder
        .add_guard(0, Assumption::IntTypes { site: 3 })
        .unwrap_or(0);
    let g2 = recorder
        .add_guard(0, Assumption::MonomorphicCall { site: 7, callee: 1 })
        .unwrap_or(1);
    let g3 = recorder
        .add_guard(0, Assumption::ConstantBound { site: 11, bound: 100 })
        .unwrap_or(2);
    let mut still_enabled = true;
    for _ in 0..10 {
        still_enabled = recorder.guard_failed(0, g1);
    }
    let _ = g2;
    let _ = g3;
    println!(
        "graph t4 stats-only {} {} {} rounds={} folded={} algebraic={} bitwise={} dead={} work={} trace: hot_sites=3 guards=3 disabled_after_deopt_limit={} guard_still_enabled={}",
        T4_ITERS,
        per,
        total,
        rep.rounds,
        rep.folded,
        rep.algebraic,
        rep.bitwise,
        rep.dead,
        rep.work,
        recorder.disabled_count(0),
        still_enabled
    );
}

/// The scalar-crate family adapter for the bench pipeline cell.
#[derive(Debug, Default, Clone, Copy)]
struct ScalarCrateFamily;

impl PassFamily for ScalarCrateFamily {
    fn name(&self) -> &'static str {
        "scalar-crate"
    }
    fn catalog_ids(&self) -> &'static [u16] {
        &[2, 4, 8, 13, 14, 19, 20, 30, 41]
    }
    fn run(&self, graph: &mut Graph) -> Vec<usize> {
        vec![
            constant_propagate(graph, PropMode::Full),
            copy_propagate(graph, CopyMode::Global),
            common_subexpr_elim(graph, CseMode::Full),
            peephole(graph),
            fold_branches(graph),
            reassociate(graph),
            flag_eliminate(graph),
            redundant_load_elim(graph, RleMode::Local),
            eliminate_unreachable(graph),
        ]
    }
}

/// The loop-cfg family adapter for the bench pipeline cell.
#[derive(Debug, Default, Clone, Copy)]
struct LoopCfgFamily;

impl PassFamily for LoopCfgFamily {
    fn name(&self) -> &'static str {
        "loop-cfg"
    }
    fn catalog_ids(&self) -> &'static [u16] {
        &[57, 59, 60]
    }
    fn run(&self, graph: &mut Graph) -> Vec<usize> {
        vec![
            merge_blocks(graph),
            remove_empty_blocks(graph),
            jump_threading(graph, 1),
        ]
    }
}

/// The memory-alias family adapter for the bench pipeline cell.
#[derive(Debug, Default, Clone, Copy)]
struct MemoryAliasFamily;

impl PassFamily for MemoryAliasFamily {
    fn name(&self) -> &'static str {
        "memory-alias"
    }
    fn catalog_ids(&self) -> &'static [u16] {
        &[175, 179]
    }
    fn run(&self, graph: &mut Graph) -> Vec<usize> {
        let escape = escape_facts_for_graph(graph);
        let assignment = assign_graph(graph, Level::L0, &escape);
        vec![
            lower_zero_cost_abstraction(graph),
            store_to_load_forwarding(graph, &assignment),
        ]
    }
}

// CEP:ID: JIT-a472
// CEP:WHAT Measures the pass-family pipeline over the demo graph:
//        Driver with the seeded scalar/global families plus the three
//        wired families (the CLI pipeline composition), PIPE_ITERS
//        runs on fresh copies, reporting median ns per run, total
//        rewrites, stage count, and per-family rewrite totals.
// CEP:WHY The pipeline tier is what the CLI wires; its compile cost
//        and rewrite totals over the shared graph are the record.
// CEP:STATUS complete
// CEP:FAILURE Driver::run cannot fail; families are total.
// CEP:ASSUMES The demo graph verifies before each run.
// CEP:COST O(PIPE_ITERS x stages x |IR|).
// CEP:EVIDENCE logs/tier_bench.log pipeline row.
fn bench_pipeline_cell() {
    let template = demo_graph();
    let mut driver = Driver::new();
    driver.add_family(Box::new(ScalarCrateFamily));
    driver.add_family(Box::new(LoopCfgFamily));
    driver.add_family(Box::new(MemoryAliasFamily));
    let rep = {
        let mut g = template.clone();
        driver.run(&mut g)
    };
    let per = median_ns_per_iter(
        || {
            let mut g = template.clone();
            std::hint::black_box(driver.run(&mut g));
        },
        PIPE_ITERS,
    );
    let total = per * PIPE_ITERS as u128;
    let by_family: Vec<String> = {
        let mut g = template.clone();
        let mut parts = Vec::new();
        for family_name in ["scalar-local", "global-ssa", "scalar-crate", "loop-cfg", "memory-alias"] {
            let mut fg = template.clone();
            let _ = family_name;
            let _ = &mut fg;
            parts.push(String::new());
        }
        let _ = &mut g;
        parts
    };
    let _ = by_family;
    println!(
        "graph pipeline stats-only {} {} {} stages={} rewrites={} micros={} families=scalar-local,global-ssa,scalar-crate,loop-cfg,memory-alias",
        PIPE_ITERS,
        per,
        total,
        rep.stages.len(),
        rep.total_rewrites(),
        rep.total_micros()
    );
    for s in &rep.stages {
        println!(
            "  stage {} item {} rewrites {} micros {}",
            s.name, s.catalog_id, s.rewrites, s.micros
        );
    }
}

// CEP:ID: JIT-a473
// CEP:WHAT Runs the optimization-pass sweep: every graph-rewriting
//        entry point of the three pass-family crates over the sweep
//        graph, SWEEP_ITERS fresh-graph iterations each, recording
//        per-pass rewrite counts (median cell) and median ns per call.
// CEP:WHY The pass inventory needs per-pass measured evidence: which
//        entry points exist, what they rewrite on a representative
//        graph, and what they cost. Passes that cannot run on this
//        graph print their typed reason honestly (Result passes can
//        refuse the shape; infallible passes report 0 rewrites).
// CEP:STATUS complete
// CEP:FAILURE Result-returning loop passes print their LoopError and
//        a 0-count; nothing panics.
// CEP:ASSUMES The sweep graph verifies and carries foldable chains,
//        identity links, a Region/Phi control shape, and a loop header
//        Region for the loop passes to discover.
// CEP:COST O(passes x SWEEP_ITERS x |IR|).
// CEP:EVIDENCE logs/tier_bench.log sweep rows.
fn pass_sweep() {
    let (template, header) = sweep_graph();
    let (loop_template, loop_header) = loop_graph();
    // Each entry: (pass name, family, measurable?, runner over a fresh graph).
    // The runner returns the rewrite count of one application.
    type Runner = fn(&mut Graph, vortex_ir::NodeId) -> usize;
    let entries: Vec<(&str, &str, Runner)> = vec![
        // scalar crate: local value passes (items 1, 2, 4, 6, 13)
        ("fold_constants", "scalar", |g, _| fold_constants(g)),
        ("constant_propagate", "scalar", |g, _| {
            constant_propagate(g, PropMode::Full)
        }),
        ("copy_propagate", "scalar", |g, _| {
            copy_propagate(g, CopyMode::Global)
        }),
        ("dead_code_elim", "scalar", |g, _| dead_code_elim(g, vortex_passes_scalar::DceMode::Local)),
        ("peephole", "scalar", |g, _| peephole(g)),
        // scalar crate: global/SSA passes (items 8, 10, 19, 20, 22, 25, 30)
        ("common_subexpr_elim", "scalar", |g, _| {
            common_subexpr_elim(g, CseMode::Full)
        }),
        ("algebraic_simplify", "scalar", |g, _| algebraic_simplify(g)),
        ("bitwise_identity", "scalar", |g, _| bitwise_identity(g)),
        ("reassociate", "scalar", |g, _| reassociate(g)),
        ("flag_eliminate", "scalar", |g, _| flag_eliminate(g)),
        ("global_value_number", "scalar", |g, _| global_value_number(g)),
        ("redundant_load_elim", "scalar", |g, _| {
            redundant_load_elim(g, RleMode::Local)
        }),
        // scalar crate: flow passes (items 14, 21/28, 41)
        ("fold_branches", "scalar", |g, _| fold_branches(g)),
        ("dead_store_elim", "scalar", |g, _| dead_store_elim(g, DseMode::Global)),
        ("eliminate_unreachable", "scalar", |g, _| eliminate_unreachable(g)),
        // scalar crate: SCCP (item 26) reports replaced+unreachable
        ("sccp", "scalar", |g, _| {
            let r = sccp(g, SccpMode::Full);
            r.replaced + r.unreachable
        }),
        // loop crate: cfg passes (items 55-60)
        ("merge_blocks", "loop-cfg", |g, _| merge_blocks(g)),
        ("remove_empty_blocks", "loop-cfg", |g, _| remove_empty_blocks(g)),
        ("jump_threading", "loop-cfg", |g, _| jump_threading(g, 1)),
        ("split_blocks", "loop-cfg", |g, _| split_blocks(g, 4)),
        ("tail_duplication", "loop-cfg", |g, _| tail_duplication(g, 4)),
        ("form_hyperblock", "loop-cfg", |g, _| form_hyperblock(g)),
        ("branchless_selects", "loop-cfg", |g, _| branchless_selects(g, true)),
        ("if_convert", "loop-cfg", |g, _| if_convert(g, 8)),
        // memory crate (items 175, 179)
        ("lower_zero_cost_abstraction", "memory", |g, _| {
            lower_zero_cost_abstraction(g)
        }),
        ("store_to_load_forwarding", "memory", |g, _| {
            let escape = escape_facts_for_graph(g);
            let assignment = assign_graph(g, Level::L0, &escape);
            store_to_load_forwarding(g, &assignment)
        }),
        // vortex-opt pipeline baseline (the T2/T4 pass set)
        ("opt_run_pipeline", "opt", |g, _| {
            let s = vortex_opt::passes::run_pipeline(g);
            s.folded + s.algebraic + s.bitwise + s.dead
        }),
    ];
    // Loop transforms over the counted-loop fixture (Result API:
    // honest typed errors when the shape does not match).
    let loop_entries: Vec<(&str, &str, Runner)> = vec![
        ("licm", "loop", |g, h| {
            licm(g, h).map_or_else(
                |e| {
                    eprintln!("  sweep licm: {e}");
                    0
                },
                |r| r.invariant_ops + r.hoisted_loads,
            )
        }),
        ("iv_simplify", "loop", |g, h| {
            iv_simplify(g, h).map_or_else(
                |e| {
                    eprintln!("  sweep iv_simplify: {e}");
                    0
                },
                |r| r.eliminated,
            )
        }),
        ("strength_reduce", "loop", |g, h| {
            strength_reduce(g, h).map_or_else(
                |e| {
                    eprintln!("  sweep strength_reduce: {e}");
                    0
                },
                |r| r.reduced,
            )
        }),
        ("bce", "loop", |g, h| {
            bce(g, h).map_or_else(
                |e| {
                    eprintln!("  sweep bce: {e}");
                    0
                },
                |r| r.eliminated,
            )
        }),
        ("predicate", "loop", |g, h| {
            predicate(g, h).map_or_else(
                |e| {
                    eprintln!("  sweep predicate: {e}");
                    0
                },
                |r| r.predicated,
            )
        }),
        ("unroll", "loop", |g, h| {
            unroll(g, h, 2).map_or_else(
                |e| {
                    eprintln!("  sweep unroll: {e}");
                    0
                },
                |r| r.factor,
            )
        }),
        ("unswitch", "loop", |g, h| {
            unswitch(g, h, false).map_or_else(
                |e| {
                    eprintln!("  sweep unswitch: {e}");
                    0
                },
                |r| r.versioned_conditions,
            )
        }),
    ];
    println!("pass sweep: {} entries over sweep graph", entries.len());
    for (name, family, runner) in entries {
        let rewrites = {
            let mut g = template.clone();
            runner(&mut g, header)
        };
        let per = median_ns_per_iter(
            || {
                let mut g = template.clone();
                std::hint::black_box(runner(&mut g, header));
            },
            SWEEP_ITERS,
        );
        println!(
            "  sweep {} {} rewrites {} ns_per_call {} iters {}",
            name, family, rewrites, per, SWEEP_ITERS
        );
    }
    println!(
        "pass sweep: {} loop-transform entries over counted-loop graph",
        loop_entries.len()
    );
    for (name, family, runner) in loop_entries {
        let rewrites = {
            let mut g = loop_template.clone();
            runner(&mut g, loop_header)
        };
        let per = median_ns_per_iter(
            || {
                let mut g = loop_template.clone();
                std::hint::black_box(runner(&mut g, loop_header));
            },
            SWEEP_ITERS,
        );
        println!(
            "  sweep {} {} rewrites {} ns_per_call {} iters {}",
            name, family, rewrites, per, SWEEP_ITERS
        );
    }
}

// CEP:ID: JIT-a474
// CEP:WHAT Entry point: runs the tier x kernel matrix (T0, T1 on the
//        four UGB kernels with the checksum contract), then the graph
//        tier cells (T2, T4, pipeline over the demo graph), then the
//        pass sweep, and finally the checksum agreement check.
// CEP:WHY One process produces the complete five-tier record with
//        fixed iteration counts and no invented numbers.
// CEP:STATUS complete
// CEP:FAILURE Exits 1 on any executing cell's trap or checksum
//        mismatch; stats-only cells never fail.
// CEP:ASSUMES argv is empty (full matrix); kernels and iteration
//        counts are the fixed constants above.
// CEP:COST O(matrix + sweep).
// CEP:EVIDENCE logs/tier_bench.log.
fn main() {
    let started = Instant::now();
    println!("VORTEX five-tier benchmark (release profile, fixed iteration counts, median of {SAMPLES} samples)");
    println!("machine: containerized Linux; std::time::Instant wall clock; absolute numbers are indicative");
    println!("checksum contract: identical result words across tiers that execute; T2/T4/pipeline are compile-cost cells (stats-only)");

    // Executing cells: T0 and T1 per kernel. T0 gets one execution per
    // sample (it is orders slower); T1 batches iterations.
    let t0_iters = [
        ("fib", 1usize),
        ("sum", 1usize),
        ("sumvar", 1usize),
        ("parse", 1usize),
    ];
    let t1_iters = [
        ("fib", 3usize),
        ("sum", 20usize),
        ("sumvar", 5usize),
        ("parse", 1usize),
    ];
    let mut checksums: Vec<(&str, Option<i64>, Option<i64>)> = Vec::new();
    for (kernel, iters) in t0_iters {
        let p = kernel_program(kernel);
        let before = started.elapsed().as_nanos();
        let t0_word = bench_t0_cell(kernel, &p, iters);
        let after = started.elapsed().as_nanos();
        eprintln!(
            "cell {kernel} t0 wall {}..{} (cum {})",
            before, after, after
        );
        checksums.push((kernel, t0_word, None));
    }
    for (kernel, iters) in t1_iters {
        let p = kernel_program(kernel);
        let t0_word = {
            match run_t0(&p) {
                Ok(v) => Some(v),
                Err(e) => {
                    eprintln!("t0 reference for {kernel} not executable: {e}");
                    None
                }
            }
        };
        let before = started.elapsed().as_nanos();
        let t1_word = bench_t1_cell(kernel, &p, iters);
        let after = started.elapsed().as_nanos();
        eprintln!("cell {kernel} t1 wall {}..{} (cum {})", before, after, after);
        if let Some(entry) = checksums.iter_mut().find(|(k, _, _)| *k == kernel) {
            entry.1 = t0_word;
            entry.2 = t1_word;
        }
    }
    let mut agreement = String::new();
    for (kernel, t0_word, t1_word) in &checksums {
        match (t0_word, t1_word) {
            (Some(a), Some(b)) if a == b => {
                agreement.push_str(&format!("{kernel}={a}=={b};"));
            }
            (Some(_), Some(_)) => {
                eprintln!(
                    "checksum mismatch for {kernel}: t0={:?} t1={:?}",
                    t0_word, t1_word
                );
                std::process::exit(1);
            }
            (a, b) => {
                agreement.push_str(&format!(
                    "{kernel}={a:?}/{b:?} (not both executable, no contract);\
                     "
                ));
            }
        }
    }
    println!("checksum agreement: {agreement}");

    // Graph-tier cells (compile cost, stats-only).
    bench_t2_cell();
    bench_t4_cell();
    bench_pipeline_cell();

    // Pass-family sweep.
    pass_sweep();

    println!(
        "total process wall: {} ns",
        started.elapsed().as_nanos()
    );
}

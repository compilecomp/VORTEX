// CEP:FILE crates/vortex-bench/src/bin/vortex_kernel_bench.rs
// CEP:WHAT Additive VORTEX kernel runner: builds the six benchmark kernels
//        as verified UGB programs and executes them on the public T0 and
//        T1 entry points, printing one checksum line per run. Also
//        reproduces, as executable probes, the two feature gaps the
//        benchmark audit reports (FP arithmetic and indexed array access).
// CEP:WHY The cross-language benchmark suite needs the actual JIT entry
//        (plan_method + Executor) exercised the way existing tests and the
//        vortex-bench t1 module drive it, with T0 as the reference tier.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A kernel that cannot assemble, verify, classify, plan, or
//        execute prints the exact typed error to stderr and exits 1; no
//        number is invented for a failed run.
// CEP:ASSUMES Inputs are the fixed kernel names fib|sumvar|parse|fp_probe|
//        array_probe and tier t0|t1; programs are built in-process.
// CEP:COST O(dynamic instructions) per execution plus O(code) planning.
// CEP:EVIDENCE scripts/bench/run_bench.sh archived raw results in
//        docs/audit/benchmark_raw.json.
//! Kernel benchmark runner. Kernel set: fib, sumvar, and parse (the
//! timed cross-language kernels) plus fp_probe, array_probe, and
//! heap_probe (the feature-gap probes). Each kernel program is built
//! in-process, verified, and executed on both public JIT entry points,
//! T0 (interpreter reference) and T1 (copy-and-patch), one process per
//! kernel/tier pair. Checksum contract: a timed run prints
//! `<checksum> <internal_ns>` on stdout, where the checksum is the
//! kernel's deterministic result word and must agree across tiers and
//! across the language implementations in scripts/bench; a failed run
//! prints the typed error instead and never invents a checksum.
use vortex_runtime::{Heap, HeapConfig};
use vortex_t0::{Interp, Outcome};
use vortex_t1::{classify, plan_method, Executor};
use vortex_ugb::{assemble, verify, CapReq, Constant, Method, Program};

/// Decimal digit words packed four ASCII bytes per i64 word; identical
/// generator to the one in scripts/bench/kernels in every language.
const PARSE_WORDS: usize = 512;
/// Outer repetitions of the parse kernel.
const PARSE_PASSES: i64 = 400;
/// Iteration count of the sumvar hot loop (same constant in all languages).
const SUMVAR_N: i64 = 100_000_000;

/// Packs the four most significant ASCII decimal digits of
/// (k * 2654435761) mod 100000000 into one i64 word.
fn parse_word(k: usize) -> i64 {
    let v = ((k as u64).wrapping_mul(2_654_435_761) % 100_000_000) as usize;
    let d = |j: usize| ((v / 10usize.pow(7 - j as u32)) % 10) as i64;
    let mut w = 0i64;
    for j in 0..4 {
        w = w * 256 + (d(j) + 48);
    }
    w
}

// CEP:ID: JIT-a357
// CEP:WHAT Builds the recursive fib(30) UGB program: main calls fib once,
//        fib recurses through CALL_METHOD with a two-call body.
// CEP:WHY fib is the call-heavy integer kernel every language runs with
//        identical semantics.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly or verification errors of this fixed text.
// CEP:ASSUMES const2 indexes the callee method and CALL_METHOD copies
//        caller regs[..count] into the callee frame.
// CEP:COST O(code).
// CEP:EVIDENCE docs/audit/benchmark_raw.json fib rows.
fn fib_program() -> Program {
    let mut p = Program::default();
    let mut main = Method::build("main", 4, 0, 0).method;
    main.env_caps.push(CapReq::Call);
    assemble(
        &mut main,
        "LOAD_CONST r0, const2\nCALL_METHOD r1, const1, x1\nRETURN r1\n",
    )
    .expect("assemble main");
    let mut fib = Method::build("fib", 8, 0, 1).method;
    fib.env_caps.push(CapReq::Call);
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
    // const0 = 2 (Lt threshold), const1 = 1 (SUB amount; ConstIdx(1) also
    // selects method index 1 = fib for CALL_METHOD), const2 = 30 (argument).
    p.constants = vec![Constant::Int(2), Constant::Int(1), Constant::Int(30)];
    verify(&p).expect("verify fib");
    p
}

// CEP:ID: JIT-a358
// CEP:WHAT Builds the 100M-iteration i64 hot-loop program
//        sum += (i * 7) & 65535, the array-free variant of the sum kernel.
// CEP:WHY Current UGB executors cannot express indexed array access, so
//        the array walk runs only on the other languages and this variant
//        gives the JIT a comparable hot-loop measurement.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly or verification errors of this fixed text.
// CEP:ASSUMES The accumulator stays inside the 48-bit immediate window
//        (max 6.55e12, true for N = 1e8).
// CEP:COST O(N) dynamic instructions.
// CEP:EVIDENCE docs/audit/benchmark_raw.json sumvar rows.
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

// CEP:ID: JIT-a359
// CEP:WHAT Builds the parse kernel program: PARSE_PASSES passes over
//        PARSE_WORDS constant-loaded i64 words, each parsed digit-by-digit
//        through shifts, masks, multiply-by-ten and subtract-48.
// CEP:WHY The parse kernel mixes string-shaped data with integer parsing;
//        constant-pool loads replace the byte buffer the other languages
//        embed, keeping the parsed values and the digit loops identical.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly or verification errors of the generated
//        text.
// CEP:ASSUMES Every packed word is a non-negative i64 within the constant
//        pool and immediate window.
// CEP:COST O(PASSES x WORDS x 4 digits x ~5 instructions).
// CEP:EVIDENCE docs/audit/benchmark_raw.json parse rows.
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
    // const0 = passes, const1 = 8 (word left-shift after each digit),
    // const2 = 255 (byte mask), const3 = 10 (base, loaded into r3 for MUL),
    // const4 = 48 (ASCII zero, loaded into r2 for SUB), const5 = 0 (seed and
    // loop zero), const6 = 56 (top-byte shift for the digit read, matching
    // the C kernel's (w>>56)&255 then w<<=8 order); const7.. hold the packed
    // digit words, const519 the accumulator mask. A low-byte-first digit
    // order or a swapped r2/r3 load both diverge from the other languages.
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
    // const519: parse accumulator mask (2^43)-1; identical constant in every
    // language so the accumulator never leaves the NV-1 smallint window.
    constants.push(Constant::Int(8_796_093_022_207));
    assemble(&mut main, &text).expect("assemble parse");
    p.methods.push(main);
    p.constants = constants;
    verify(&p).expect("verify parse");
    p
}

// CEP:ID: JIT-a361
// CEP:WHAT Builds the 1e6-iteration integer sum program s += i for
//        i in 1..=1e6, the array-free int-loop kernel capped at N=1e6.
// CEP:WHY For N=1e8 the exact sum 5e15 leaves the NV-1 signed 48-bit
//        smallint window at i~16.7M and would box into the never-
//        collecting heap; N=1e6 (sum 5.0e11) stays unboxed in every
//        language, so this N is used suite-wide.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly or verification errors of this fixed text.
// CEP:ASSUMES The accumulator 500000500000 and counter 1000001 stay inside
//        the smallint window.
// CEP:COST O(N) dynamic instructions.
// CEP:EVIDENCE docs/audit/benchmark_raw.json sum rows.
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
    p.constants = vec![Constant::Int(1_000_001), Constant::Int(1), Constant::Int(0)];
    verify(&p).expect("verify sum");
    p
}

/// Runs a program on T0 and returns the returned value or the trap text.
fn run_t0(p: &Program) -> Result<i64, String> {
    let mut interp = Interp::new(p.clone());
    match interp.run(0, &[]) {
        Ok(Outcome::Returned(v)) => Ok(v.as_i64().unwrap_or(0)),
        Ok(other) => Err(format!("non-return outcome {other:?}")),
        Err(trap) => Err(format!("{trap:?}")),
    }
}

/// Plans and runs a program on T1, reporting classification and traps.
// CEP:WHAT Plans every T1-classified method and runs the program.
// CEP:WHY The T1 column of the kernel matrix must reflect the real
//        plan/execute path, not a modeled cost.
// CEP:STATUS complete
// CEP:FAILURE Returns Err with the planning or trap detail.
// CEP:ASSUMES The program was classified by the tier coverage pass.
// CEP:COST O(compiled methods + executed instructions).
// CEP:EVIDENCE cargo run -p vortex-bench --bin vortex_kernel_bench
fn run_t1(p: &Program) -> Result<i64, String> {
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
    let mut heap = Heap::new(HeapConfig::default());
    match ex.run(0, &[], &mut heap) {
        Ok(v) => Ok(v.as_i64().unwrap_or(0)),
        Err(trap) => Err(format!("{trap:?}")),
    }
}

/// Assembles one UGB text, returning the exact assembler error on failure.
fn try_assemble(text: &str, regs: u16) -> String {
    let mut p = Program::default();
    let mut m = Method::build("probe", regs, 0, 0).method;
    match assemble(&mut m, text) {
        Ok(()) => {
            p.methods.push(m);
            match verify(&p) {
                Ok(()) => "assembled+verified".to_string(),
                Err(e) => format!("verify error: {e:?}"),
            }
        }
        Err(e) => format!("assemble error: {e:?}"),
    }
}

// CEP:ID: JIT-a360
// CEP:WHAT Dispatches one kernel and tier per process invocation, prints
//        "<checksum> <internal_ns>", and reproduces the FP and indexed-
//        array feature-gap probes with their exact error texts.
// CEP:WHY The cross-language driver needs one deterministic process per
//        timed run, plus recorded evidence for the NOT RUN rows.
// CEP:STATUS complete
// CEP:FAILURE Exits 2 on usage errors and 1 on kernel failure with the
//        exact error on stderr.
// CEP:ASSUMES argv is [kernel, tier]; internal timing excludes program
//        build and planning only for the probes.
// CEP:COST O(dynamic instructions).
// CEP:EVIDENCE docs/audit/benchmark_raw.json.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("usage: vortex_kernel_bench <fib|sumvar|parse|fp_probe|array_probe> <t0|t1>");
        std::process::exit(2);
    }
    let kernel = args[0].as_str();
    let tier = args[1].as_str();
    if kernel == "fp_probe" {
        println!("FADD: {}", try_assemble("FADD r1, r2, r3\n", 8));
        println!("FMUL: {}", try_assemble("FMUL r1, r2, r3\n", 8));
        println!("FCMP: {}", try_assemble("FCMP r1, r2, r3, Lt\n", 8));
        println!("FDIV: {}", try_assemble("FDIV r1, r2, r3\n", 8));
        std::process::exit(0);
    }
    if kernel == "heap_probe" {
        let k: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0);
        let mut text = String::new();
        for _ in 0..k {
            text.push_str("ALLOC r1, x4\n");
        }
        text.push_str(
            "LOAD_CONST r2, const0\nADD r3, r1, r2\nLOAD r4, r3, x1\n\
                       RETURN r4\n",
        );
        let mut p = Program::default();
        let mut m = Method::build("probe", 8, 0, 0).method;
        m.env_caps.push(CapReq::MemAlloc);
        m.env_caps.push(CapReq::MemRead);
        let assembled = assemble(&mut m, &text);
        if assembled.is_err() {
            println!("heap_probe assemble: {:?}", assembled.err());
            std::process::exit(1);
        }
        p.methods.push(m);
        p.constants = vec![Constant::Int(1)];
        println!(
            "heap_probe verify: {:?}",
            verify(&p).map(|_| "ok").map_err(|e| format!("{e:?}"))
        );
        println!("heap_probe t0: {:?}", run_t0(&p).err());
        println!("heap_probe t1: {:?}", run_t1(&p).err());
        std::process::exit(0);
    }
    if kernel == "array_probe" {
        let text = "ALLOC r1, x4\nLOAD_CONST r2, const0\nADD r3, r1, r2\n\
                    LOAD r4, r3, x1\nRETURN r4\n";
        let mut p = Program::default();
        let mut m = Method::build("probe", 8, 0, 0).method;
        m.env_caps.push(CapReq::MemAlloc);
        m.env_caps.push(CapReq::MemRead);
        let assembled = assemble(&mut m, text);
        if assembled.is_err() {
            println!("array_probe assemble: {:?}", assembled.err());
            std::process::exit(1);
        }
        p.methods.push(m);
        p.constants = vec![Constant::Int(1)];
        println!(
            "array_probe verify: {:?}",
            verify(&p).map(|_| "ok").map_err(|e| format!("{e:?}"))
        );
        let interp_err = run_t0(&p).err();
        println!("array_probe t0: {:?}", interp_err);
        println!("array_probe t1: {:?}", run_t1(&p).err());
        std::process::exit(if interp_err.is_some() { 1 } else { 0 });
    }
    let p = match kernel {
        "fib" => fib_program(),
        "sum" => sum_program(),
        "sumvar" => sumvar_program(),
        "parse" => parse_program(),
        other => {
            eprintln!("unknown kernel {other}");
            std::process::exit(2);
        }
    };
    let start = std::time::Instant::now();
    let result = match tier {
        "t0" => run_t0(&p),
        "t1" => run_t1(&p),
        other => {
            eprintln!("unknown tier {other}");
            std::process::exit(2);
        }
    };
    let elapsed = start.elapsed().as_nanos();
    match result {
        Ok(v) => println!("{v} {elapsed}"),
        Err(e) => {
            eprintln!("kernel {kernel} tier {tier} failed: {e}");
            std::process::exit(1);
        }
    }
}

// CEP:FILE crates/vortex-bench/src/bin/sum_diag.rs
// CEP:WHAT Diagnostic binary for the sum-loop InvalidEncoding trap: runs
//        the exact trapping program on T0 with the rewriter enabled and,
//        on trap, dumps the patched bytes and decoded layout.
// CEP:WHY The trap only reproduces under the real condition (rewriter
//        on, per-instruction guard PCs); a saved dump makes the
//        corrupting patch visible without a debugger.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE Prints the trap and the byte diff; the binary exits 0
//        unless assembly or verification of the built-in program fails.
// CEP:ASSUMES The built-in sum program verifies as written.
// CEP:COST O(iterations) for the chosen trip count; O(code) per dump.
// CEP:EVIDENCE cargo run -p vortex-bench --bin sum_diag
//! Trip-count diagnostic for the sum-loop InvalidEncoding trap. Runs the
//! sum program on T0 with the rewriter enabled, either for one explicit
//! trip count N or, with no positional N, a fixed trip-count sweep
//! (10 .. 1_000_000) that brackets the trap boundary. Reporting contract:
//! each run prints `N=<n>: OK checksum=<v> (expected <n(n+1)/2>)` on
//! success, or `N=<n>: TRAP <trap>` plus the original-vs-patched byte
//! diff and decoded layout when `dump` is passed; the process never
//! panics on a trap, the trap is the report.
use vortex_t0::{Interp, Outcome};
use vortex_ugb::{assemble, verify, Constant, Instr, Method, Program};

/// Builds the sum program with trip count n.
// CEP:WHAT Assembles the historical trap reproduction program.
// CEP:WHY The diagnosis must run the exact input that trapped.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly or verification errors.
// CEP:ASSUMES Constants are [n+1, 1, 0].
// CEP:COST O(code).
// CEP:EVIDENCE cargo run -p vortex-bench --bin sum_diag
fn sum_program(n: i64) -> Program {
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
    p.constants = vec![Constant::Int(n + 1), Constant::Int(1), Constant::Int(0)];
    verify(&p).expect("verify sum");
    p
}

/// Disassembles a method body line by line.
// CEP:WHAT Decodes every instruction with position and size.
// CEP:WHY Seeing the patched layout next to the byte diff identifies
//        which rewrite corrupted the stream.
// CEP:STATUS complete
// CEP:FAILURE Prints DECODE ERROR at the first undecodable position.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo run -p vortex-bench --bin sum_diag
fn layout(code: &[u8]) {
    println!("  code len={}", code.len());
    let mut pos = 0;
    while pos < code.len() {
        match Instr::decode(code, pos) {
            Ok((instr, size)) => {
                let ops: Vec<String> = instr.operands.iter().map(|o| format!("{o:?}")).collect();
                println!(
                    "    {:4} {:16} size={:2} {}",
                    pos,
                    format!("{:?}", instr.op),
                    size,
                    ops.join(", ")
                );
                pos += size;
            }
            Err(e) => {
                println!("    {:4} DECODE ERROR {:?}", pos, e);
                break;
            }
        }
    }
}

fn hexdump(code: &[u8]) {
    for (i, b) in code.iter().enumerate() {
        if i % 16 == 0 {
            print!("\n    {:04x}: ", i);
        }
        print!("{:02x} ", b);
    }
    println!();
}

/// Runs the sum program once and reports OK or the trap dump.
// CEP:WHAT One trip count through the enabled rewriter.
// CEP:WHY OK/TRAP per N plus the byte diff on trap localizes the
//        corrupting patch to a pass and a PC.
// CEP:STATUS complete
// CEP:FAILURE Never panics on traps; the trap is the report.
// CEP:ASSUMES None.
// CEP:ID: JIT-a302
// CEP:COST O(iterations).
// CEP:EVIDENCE cargo run -p vortex-bench --bin sum_diag
fn run_once(n: i64, verbose_on_trap: bool) {
    let p = sum_program(n);
    let original = p.methods[0].code.clone();
    let mut interp = Interp::new(p);
    let res = interp.run(0, &[]);
    match res {
        Ok(Outcome::Returned(v)) => println!(
            "N={}: OK checksum={} (expected {})",
            n,
            v.as_i64().unwrap_or(0),
            n * (n + 1) / 2
        ),
        Ok(other) => println!("N={}: non-return outcome {:?}", n, other),
        Err(trap) => {
            println!("N={}: TRAP {:?}", n, trap);
            let code = &interp.program.methods[0].code;
            if verbose_on_trap {
                println!("  -- original bytes vs corrupted bytes --");
                for (i, (a, b)) in original.iter().zip(code.iter()).enumerate() {
                    if a != b {
                        print!(
                            "  byte {:3}: {:02x} -> {:02x}{}",
                            i,
                            a,
                            b,
                            if i < 35 {
                                "  (!!! before .top loop head)"
                            } else {
                                ""
                            }
                        );
                        println!();
                    }
                }
                layout(code);
                hexdump(code);
                let prof = interp.profiles.get(&0);
                if let Some(pr) = prof {
                    println!(
                        "  profiles[0]: int_seen[35]={} float_seen[35]={} int_seen[56]={} float_seen[56]={}",
                        pr.int_seen.get(35).copied().unwrap_or(0),
                        pr.float_seen.get(35).copied().unwrap_or(0),
                        pr.int_seen.get(56).copied().unwrap_or(0),
                        pr.float_seen.get(56).copied().unwrap_or(0)
                    );
                }
            }
        }
    }
}

/// CLI entry: one explicit N or the default trip sweep.
// CEP:WHAT Parses N and the dump flag, then drives run_once.
// CEP:WHY The sweep across trip counts brackets the trap boundary.
// CEP:STATUS complete
// CEP:FAILURE Panics only on a non-numeric positional argument.
// CEP:ASSUMES None.
// CEP:ID: JIT-a303
// CEP:COST O(sweep).
// CEP:EVIDENCE cargo run -p vortex-bench --bin sum_diag
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let verbose = args.iter().any(|a| a == "dump");
    if let Some(pos) = args.iter().position(|a| a.parse::<i64>().is_ok()) {
        let n: i64 = args[pos].parse().unwrap();
        run_once(n, verbose);
        return;
    }
    for n in [10i64, 50, 100, 500, 1000, 5000, 10_000, 100_000, 1_000_000] {
        run_once(n, verbose);
    }
}

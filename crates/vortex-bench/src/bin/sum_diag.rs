// Diagnostic 2 for the sum t0 InvalidEncoding { offset: 128 } trap.
// Runs the sum program on T0 with the REWRITER ENABLED (the real A
// condition), for a range of N trip counts, printing OK/TRAP per N.
// On trap it dumps the interp's actual patched method bytes and the
// decoded layout so the corrupting patch is visible.
use vortex_t0::{Interp, Outcome};
use vortex_ugb::{assemble, verify, Constant, Instr, Method, Program};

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

fn layout(code: &[u8]) {
    println!("  code len={}", code.len());
    let mut pos = 0;
    while pos < code.len() {
        match Instr::decode(code, pos) {
            Ok((instr, size)) => {
                let ops: Vec<String> = instr.operands.iter().map(|o| format!("{o:?}")).collect();
                println!("    {:4} {:16} size={:2} {}", pos, format!("{:?}", instr.op), size, ops.join(", "));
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
                        print!("  byte {:3}: {:02x} -> {:02x}{}", i, a, b,
                               if i < 35 { "  (!!! before .top loop head)" } else { "" });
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

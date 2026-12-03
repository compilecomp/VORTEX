// CEP:FILE crates/vortex-t0/tests/common/mod.rs
// CEP:WHAT Shared builders and assertions for the T0 rewriter regression
//        matrices: program assembly, deterministic warm-ups that arm a
//        candidate while the tick-1 guard spans it, profile and inline-
//        cache seeding, and patch-state/decode-integrity assertions.
// CEP:WHY Both matrix files exercise the same rewriter safety contract;
//        one helper module keeps the 50+50 variations readable.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE Panics inside a failing assertion abort the calling test.
// CEP:ASSUMES Programs are verified before interpretation.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:EVIDENCE cargo test -p vortex-t0
// CEP:ASSUMES This shared module is compiled once per regression-matrix
//        binary, so per-binary dead-code liveness cannot see cross-target
//        usage: every helper here is used by at least one matrix binary,
//        and a helper dead across all matrices must be deleted, not kept
//        by this allow.
#![allow(clippy::expect_used, clippy::unwrap_used, dead_code)]

pub use vortex_nv1::Value;
pub use vortex_t0::{InlineCache, Interp, Outcome, Rewriter};
pub use vortex_ugb::{assemble, verify, Constant, Instr, Method, Op, Program};

/// Policy default: integer observations before ADD specialization.
pub const SPEC_AFTER: u64 = 8;
/// Policy default: executions before super formation.
pub const SUPER_AFTER: u64 = 2;
/// Trip count of the historical sum-loop trigger reproduction.
pub const TRIGGER_TRIP: i64 = 32;

/// Builds a one-method program from assembly text.
// CEP:WHAT Assembles a single-method program with constants.
// CEP:WHY Tests read as bytecode source, matching the design examples.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly or verify errors; shapes are fixed.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn program_from(name: &str, regs: u16, constants: Vec<Constant>, src: &str) -> Program {
    let mut p = Program::default();
    let mut m = Method::build(name, regs, 0, 0).method;
    assemble(&mut m, src).expect("assemble");
    p.methods.push(m);
    p.constants = constants;
    verify(&p).expect("verify");
    p
}

/// Builds the historical sum-loop program: SUM(1..=n) with a CMP+JUMP
/// back-edge and a hot ADD at the loop head.
// CEP:WHAT The exact program shape that trapped pre-fix.
// CEP:WHY The trigger must be the diagnosed input, not an approximation.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly errors.
// CEP:ASSUMES Constants are [n+1, 1, 0].
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn sum_program(n: i64) -> Program {
    let mut p = Program::default();
    let mut m = Method::build("main", 8, 0, 0).method;
    assemble(
        &mut m,
        "LOAD_CONST r1, const0\nLOAD_CONST r2, const1\nLOAD_CONST r3, const2\n\
         LOAD_CONST r5, const1\nLOAD_CONST r4, const2\n.top:\nADD r4, r4, r5\n\
         ADD_IMM r6, r5, 1\nMOV r5, r6\nCMP r3, r5, r1, Lt\n\
         JUMP_IF_TRUE r3, .top\nRETURN r4\n",
    )
    .expect("assemble sum");
    p.methods.push(m);
    p.constants = vec![Constant::Int(n + 1), Constant::Int(1), Constant::Int(0)];
    verify(&p).expect("verify sum");
    p
}

/// Builds the guard-spanning countdown: the CMP+JUMP_IF_TRUE pair sits at
/// instruction two, so the per-run first pass always sees the pair span
/// under the guard PC.
// CEP:WHAT Countdown whose pair is armed but never patchable during runs.
// CEP:WHY Deterministic warm-up: real runs arm the site via exec counts
//        while the tick-1 pass guard spans the pair, so the pair stays
//        unpatched and the explicit phase controls the outcome.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly errors.
// CEP:ASSUMES Warm trips are small so each run executes under 17
//        instructions and only the tick-1 pass fires.
// CEP:COST O(instructions).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn countdown_program() -> Program {
    program_from(
        "count",
        6,
        vec![Constant::Int(0), Constant::Int(1)],
        "LOAD_CONST r2, const0\n.loop:\nCMP r3, r0, r2, Eq\n\
         JUMP_IF_TRUE r3, .exit\nLOAD_CONST r1, const1\nSUB r0, r0, r1\n\
         JUMP .loop\n.exit:\nRETURN r0\n",
    )
}

/// Warms the countdown so the CMP site is hot but unpatched.
// CEP:WHAT Runs the countdown twice at trip 2 and returns interp+cmp pos.
// CEP:WHY Two runs give exec_count >= SUPER_AFTER at the pair while the
//        tick-1 guard spans it, leaving the fusion pending deterministically.
// CEP:STATUS complete
// CEP:FAILURE Panics if a warm run does not return 0.
// CEP:ASSUMES The countdown program layout is unchanged.
// CEP:COST O(instructions).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn countdown_warmed() -> (Interp, usize) {
    let p = countdown_program();
    let cmp_pos = find_first(&p, 0, Op::Cmp).expect("cmp pos");
    let mut interp = Interp::new(p);
    for _ in 0..2 {
        match interp
            .run(0, &[Value::from_i64(2).expect("int")])
            .expect("warm run")
        {
            Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(0)),
            other => panic!("expected Returned, got {other:?}"),
        }
    }
    assert!(
        interp.exec_count(0, cmp_pos) >= SUPER_AFTER,
        "site must be hot"
    );
    (interp, cmp_pos)
}

/// Builds the load-add-store program with the triple at instruction one.
// CEP:WHAT Triple whose span contains the tick-1 guard PC.
// CEP:WHY Same deterministic warm-up trick as the countdown pair.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly or verification errors.
// CEP:ASSUMES The method declares one local slot.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn las_program() -> Program {
    las_program_src(
        "las",
        "LOAD_LOCAL r0, local0\nADD_IMM r0, r0, 1\nSTORE_LOCAL local0, r0\nRETURN r0\n",
        1,
    )
}

/// Builds a load-add-store-shaped program with one local slot.
// CEP:WHAT Triple-shaped program builder with a declared local slot.
// CEP:WHY The verifier rejects local references without declared slots,
//        and every triple variation needs one.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly or verification errors.
// CEP:ASSUMES The source references registers r0..r11 and local slots
//        below the declared count.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn las_program_src(name: &str, src: &str, locals: u16) -> Program {
    let mut p = Program::default();
    // Twelve registers cover every mismatch variation (r0..r11).
    let mut m = Method::build(name, 12, locals, 0).method;
    assemble(&mut m, src).expect("assemble las variant");
    p.methods.push(m);
    verify(&p).expect("verify las variant");
    p
}

/// Warms the load-add-store so the triple is hot but unpatched.
// CEP:WHAT Runs the triple twice and returns interp+site pos.
// CEP:WHY The triple needs exec_count >= SUPER_AFTER at its head.
// CEP:STATUS complete
// CEP:FAILURE Panics when the site is not hot after two runs.
// CEP:ASSUMES Each warm run traps at ADD_IMM on the undefined local,
//        after LOAD_LOCAL counted toward the heat threshold.
// CEP:COST O(instructions).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn las_warmed() -> (Interp, usize) {
    let p = las_program();
    let pos = find_first(&p, 0, Op::LoadLocal).expect("las pos");
    let mut interp = Interp::new(p);
    for _ in 0..2 {
        // The local slot is undefined, so each run traps at ADD_IMM
        // after LOAD_LOCAL executed; the trap is expected and the
        // execution count at the triple head is what warms the site.
        let _ = interp.run(0, &[Value::from_i64(0).expect("int")]);
    }
    assert!(interp.exec_count(0, pos) >= SUPER_AFTER, "site must be hot");
    (interp, pos)
}

/// Builds an ADD candidate program and seeds its profile feedback.
// CEP:WHAT ADD site with int_seen >= SPEC_AFTER and no float feedback.
// CEP:WHY Direct profile seeding arms the specialization without runs,
//        making guard-offset tests fully deterministic.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly errors.
// CEP:ASSUMES profiles and its slots are public test surfaces.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn add_site_armed(ints: u64, floats: u64) -> (Interp, usize) {
    let p = program_from(
        "add",
        4,
        vec![Constant::Int(2)],
        "LOAD_CONST r0, const0\nLOAD_CONST r1, const0\nADD r2, r0, r1\nRETURN r2\n",
    );
    let add_pos = find_first(&p, 0, Op::Add).expect("add pos");
    let mut interp = Interp::new(p);
    let slots = interp.profiles.entry(0).or_default();
    slots.int_seen.resize(64, 0);
    slots.float_seen.resize(64, 0);
    slots.int_seen[add_pos] = ints;
    slots.float_seen[add_pos] = floats;
    (interp, add_pos)
}

/// Builds a two-method program and arms the call site's inline cache.
// CEP:WHAT Monomorphic call site with hits >= inline_after.
// CEP:WHY Direct cache seeding arms call inlining without execution.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly errors.
// CEP:ASSUMES CALL_METHOD's ConstIdx selects the callee method index.
// CEP:COST O(code).
// CEP:ID: JIT-a294
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn call_site_armed(hits: u64, distinct_keys: u32) -> (Interp, usize) {
    let mut p = Program::default();
    let mut main = Method::build("main", 4, 0, 0).method;
    main.env_caps.push(vortex_ugb::CapReq::Call);
    assemble(
        &mut main,
        "LOAD_CONST r0, const0\nCALL_METHOD r1, const1, x1\nRETURN r1\n",
    )
    .expect("assemble main");
    let mut callee = Method::build("callee", 2, 0, 0).method;
    assemble(&mut callee, "LOAD_CONST r0, const0\nRETURN r0\n").expect("assemble callee");
    p.methods.push(main);
    p.methods.push(callee);
    p.constants = vec![Constant::Int(5), Constant::Int(1)];
    verify(&p).expect("verify call");
    let call_pos = find_first(&p, 0, Op::CallMethod).expect("call pos");
    let mut interp = Interp::new(p);
    let mut cache = InlineCache::new();
    for k in 1..=distinct_keys.max(1) {
        let _ = cache.lookup(k as u32);
    }
    cache.hits = hits;
    interp.caches.insert((0, call_pos), cache);
    (interp, call_pos)
}

/// Builds a JUMP followed by one dead instruction.
// CEP:WHAT Dead-code candidate site after an unconditional JUMP.
// CEP:WHY The dead-code rule must respect the guard and patch whole
//        instructions, never a single byte.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly errors.
// CEP:ASSUMES The dead instruction is not a branch target.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn dead_code_program() -> (Program, usize, usize) {
    let p = program_from(
        "dead",
        2,
        vec![Constant::Int(7)],
        "LOAD_CONST r0, const0\nJUMP .over\nLOAD_CONST r1, const0\n\
         .over:\nRETURN r0\n",
    );
    let jump_pos = find_first(&p, 0, Op::Jump).expect("jump pos");
    let jump_size = size_at(&p, 0, jump_pos);
    let next = jump_pos + jump_size;
    (p, jump_pos, next)
}

/// Runs the sum program and returns the checksum.
// CEP:WHAT Full-run helper for the sum trigger family.
// CEP:WHY The trigger asserts end-to-end behavior with the rewriter on.
// CEP:STATUS complete
// CEP:FAILURE Panics on trap or non-return outcomes.
// CEP:ASSUMES None.
// CEP:COST O(iterations).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn run_sum(n: i64) -> i64 {
    let mut interp = Interp::new(sum_program(n));
    match interp.run(0, &[]).expect("sum run") {
        Outcome::Returned(v) => v.as_i64().expect("int"),
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// Returns the position of the first instruction with the opcode.
// CEP:WHAT Linear decode scan for the first opcode match.
// CEP:WHY Tests anchor guard offsets at real candidate positions.
// CEP:STATUS complete
// CEP:FAILURE None when absent.
// CEP:ASSUMES The code decodes cleanly.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn find_first(p: &Program, method: u32, op: Op) -> Option<usize> {
    let code = p.method(method)?.code.clone();
    let mut pos = 0;
    while pos < code.len() {
        let (instr, size) = Instr::decode(&code, pos).ok()?;
        if instr.op == op {
            return Some(pos);
        }
        pos += size;
    }
    None
}

/// Returns the encoded size of the instruction at pos.
// CEP:WHAT Decodes one instruction for its size.
// CEP:WHY Guard boundary offsets must use real encoding sizes.
// CEP:STATUS complete
// CEP:FAILURE Panics on decode errors; positions are instruction starts.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn size_at(p: &Program, method: u32, pos: usize) -> usize {
    let code = p.method(method).expect("method").code.clone();
    Instr::decode(&code, pos).expect("decode").1
}

/// Returns the opcode at pos.
// CEP:WHAT Decodes one instruction for its opcode.
// CEP:WHY Patch-state assertions read the opcode at the site.
// CEP:STATUS complete
// CEP:FAILURE Panics on decode errors.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn op_at(p: &Program, method: u32, pos: usize) -> Op {
    let code = p.method(method).expect("method").code.clone();
    Instr::decode(&code, pos).expect("decode").0.op
}

/// Returns a clone of the method code bytes.
// CEP:WHAT Copies the current method bytes.
// CEP:WHY Byte-identity assertions need snapshots.
// CEP:STATUS complete
// CEP:FAILURE Panics when the method is absent.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn code_of(p: &Program, method: u32) -> Vec<u8> {
    p.method(method).expect("method").code.clone()
}

/// Decodes the whole method and reports whether it reaches the end.
// CEP:WHAT Full linear decode walk.
// CEP:WHY Patch integrity means every byte decodes to the end.
// CEP:STATUS complete
// CEP:FAILURE None.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn full_decode_ok(p: &Program, method: u32) -> bool {
    let code = p.method(method).expect("method").code.clone();
    let mut pos = 0;
    while pos < code.len() {
        match Instr::decode(&code, pos) {
            Ok((_, size)) => pos += size,
            Err(_) => return false,
        }
    }
    pos == code.len()
}

/// Asserts an armed ADD site stays unspecialized under the guard.
// CEP:WHAT Deferred-state assertion for ADD specialization.
// CEP:WHY The guard defers candidates spanning the PC; the site keeps
//        its original opcode and the code stays byte-identical.
// CEP:STATUS complete
// CEP:FAILURE Panics when the site was patched or bytes moved.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn assert_add_deferred(guard: usize) {
    let (mut interp, pos) = add_site_armed(SPEC_AFTER, 0);
    let before = code_of(&interp.program, 0);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, guard);
    assert_eq!(
        op_at(&interp.program, 0, pos),
        Op::Add,
        "site must stay ADD"
    );
    assert_eq!(code_of(&interp.program, 0), before, "bytes must not move");
}

/// Asserts an armed ADD site specializes under a clear guard.
// CEP:WHAT Patched-state assertion for ADD specialization.
// CEP:WHY Deferral must not leak into patches the guard does not span.
// CEP:STATUS complete
// CEP:FAILURE Panics when the site did not become ADD_INT.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn assert_add_patched(guard: usize) {
    let (mut interp, pos) = add_site_armed(SPEC_AFTER, 0);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, guard);
    assert_eq!(
        op_at(&interp.program, 0, pos),
        Op::AddInt,
        "site must be ADD_INT"
    );
}

/// Asserts the warmed countdown pair stays unfused under the guard.
// CEP:WHAT Deferred-state assertion for CMP_BRANCH fusion.
// CEP:WHY The pair span under the guard must defer, not patch.
// CEP:STATUS complete
// CEP:FAILURE Panics when the pair fused anyway.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn assert_pair_deferred(guard: usize) {
    let (mut interp, cmp_pos) = countdown_warmed();
    let before = code_of(&interp.program, 0);
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, guard);
    assert!(
        !code_contains(&interp.program, 0, Op::SuperCmpBranch),
        "pair must stay unfused"
    );
    assert_eq!(code_of(&interp.program, 0), before, "bytes must not move");
    let _ = cmp_pos;
}

/// Asserts the warmed countdown pair fuses under a clear guard.
// CEP:WHAT Patched-state assertion for CMP_BRANCH fusion.
// CEP:WHY A guard outside the span must let the fusion through.
// CEP:STATUS complete
// CEP:FAILURE Panics when the fusion did not apply.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn assert_pair_patched(guard: usize) {
    let (mut interp, _cmp_pos) = countdown_warmed();
    let mut rw = Rewriter::new();
    rw.maybe_rewrite(&mut interp, 0, guard);
    assert!(
        code_contains(&interp.program, 0, Op::SuperCmpBranch),
        "pair must fuse"
    );
}

/// Reports whether any decoded instruction has the opcode.
// CEP:WHAT Whole-method opcode search.
// CEP:WHY Super formation assertions scan the patched code.
// CEP:STATUS complete
// CEP:FAILURE Panics on decode errors.
// CEP:ASSUMES None.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn code_contains(p: &Program, method: u32, op: Op) -> bool {
    let code = p.method(method).expect("method").code.clone();
    let mut pos = 0;
    while pos < code.len() {
        let (instr, size) = Instr::decode(&code, pos).expect("decode");
        if instr.op == op {
            return true;
        }
        pos += size;
    }
    false
}

/// Runs the recursive fib program and returns fib(n).
// CEP:WHAT Two-method-free recursion through call/return frames.
// CEP:WHY Frame, call, and guard interactions need a real recursion.
// CEP:STATUS complete
// CEP:FAILURE Panics on trap or wrong result.
// CEP:ASSUMES The fib program is verified before the run.
// CEP:COST O(fib calls).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn run_fib(n: i64) -> i64 {
    let mut p = Program::default();
    let mut fib = Method::build("fib", 8, 0, 0).method;
    fib.env_caps.push(vortex_ugb::CapReq::Call);
    assemble(
        &mut fib,
        "LOAD_CONST r1, const0\nCMP r2, r0, r1, Lt\nJUMP_IF_TRUE r2, .base\n\
         LOAD_CONST r1, const1\nSUB r3, r0, r1\nMOV r7, r0\nMOV r0, r3\nCALL_METHOD r4, const0, x1\n\
         MOV r0, r4\nLOAD_CONST r1, const0\nSUB r3, r7, r1\nMOV r0, r3\nCALL_METHOD r5, const0, x1\n\
         ADD r6, r4, r5\nRETURN r6\n.base:\nRETURN r0\n",
    )
    .expect("assemble fib");
    p.methods.push(fib);
    p.constants = vec![Constant::Int(2), Constant::Int(1)];
    verify(&p).expect("verify fib");
    let mut interp = Interp::new(p);
    match interp
        .run(0, &[Value::from_i64(n).expect("int")])
        .expect("fib run")
    {
        Outcome::Returned(v) => v.as_i64().expect("int"),
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// Builds the mandelbrot escape-count program from the t0 suite.
// CEP:WHAT Assembles the fused-pair corruption reproduction program.
// CEP:WHY The historical InvalidEncoding trap came from this exact
//        program; the matrix must use the diagnosed input.
// CEP:STATUS complete
// CEP:FAILURE Panics on assembly or verification errors.
// CEP:ASSUMES Constants are the nine mandelbrot pool entries.
// CEP:COST O(code).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn mandel_program(iters: i64) -> Program {
    let mut p = Program::default();
    let mut m = Method::build("mandel", 17, 0, 0).method;
    assemble(
        &mut m,
        "LOAD_CONST r2, const0\nLOAD_CONST r3, const1\nLOAD_CONST r5, const2\n\
         LOAD_CONST r6, const3\nLOAD_CONST r7, const4\nLOAD_CONST r8, const5\n\
         LOAD_CONST r15, const6\nLOAD_CONST r16, const7\n\
         .outer:\nLOAD_CONST r0, const8\nLOAD_CONST r1, const8\nLOAD_CONST r4, const5\n\
         .inner:\nMUL r9, r0, r0\nMUL r10, r1, r1\nSUB r11, r9, r10\nADD r11, r11, r2\n\
         ADD r12, r0, r0\nMUL r12, r12, r1\nADD r12, r12, r3\nMOV r0, r11\nMOV r1, r12\n\
         MUL r9, r0, r0\nMUL r10, r1, r1\nADD r13, r9, r10\nCMP r14, r13, r7, Gt\n\
         JUMP_IF_TRUE r14, .escaped\nADD r4, r4, r6\nCMP r14, r4, r5, Lt\n\
         JUMP_IF_TRUE r14, .inner\nJUMP .next\n.escaped:\nADD r8, r8, r6\n.next:\n\
         ADD r2, r2, r15\nCMP r14, r2, r16, Lt\nJUMP_IF_TRUE r14, .outer\nRETURN r8\n",
    )
    .expect("assemble mandel");
    p.methods.push(m);
    p.constants = vec![
        Constant::Float(-0.5),
        Constant::Float(0.3),
        Constant::Int(iters),
        Constant::Int(1),
        Constant::Float(4.0),
        Constant::Int(0),
        Constant::Float(0.05),
        Constant::Float(0.5),
        Constant::Float(0.0),
    ];
    verify(&p).expect("verify mandel");
    p
}

/// Plain-Rust reference for the mandelbrot escape count.
// CEP:WHAT Bit-exact f64 reference with the identical op order.
// CEP:WHY The interpreter count must match a trustworthy oracle.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES f64 arithmetic follows IEEE-754 in both paths.
// CEP:COST O(columns x iterations).
// CEP:ID: JIT-a306
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn mandel_reference(iters: i64) -> i64 {
    let mut expected = 0i64;
    let mut cr = -0.5f64;
    while cr < 0.5 {
        let (mut zr, mut zi) = (0.0f64, 0.0f64);
        let mut escaped = false;
        for _ in 0..iters {
            let zr2 = zr * zr;
            let zi2 = zi * zi;
            let nzr = (zr2 - zi2) + cr;
            let nzi = (zr + zr) * zi + 0.3;
            zr = nzr;
            zi = nzi;
            if zr * zr + zi * zi > 4.0 {
                escaped = true;
                break;
            }
        }
        if escaped {
            expected += 1;
        }
        cr += 0.05;
    }
    expected
}

/// Runs the mandelbrot program and returns its escape count.
// CEP:WHAT Full T0 run with the internal rewriter enabled.
// CEP:WHY End-to-end trigger evidence under the real guard interleaving.
// CEP:STATUS complete
// CEP:FAILURE Panics on trap or non-integer results.
// CEP:ASSUMES None.
// CEP:COST O(columns x iterations).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn run_mandel(iters: i64) -> i64 {
    let mut interp = Interp::new(mandel_program(iters));
    match interp.run(0, &[]).expect("mandel run") {
        Outcome::Returned(v) => v.as_i64().expect("int count"),
        other => panic!("expected Returned, got {other:?}"),
    }
}

/// Builds and warms the fused-target trigger geometry.
// CEP:WHAT Pair, dead JUMP, and escape target with the pair hot.
// CEP:WHY The matrix's central shape: the same pass that fuses the pair
//        must keep the escape target alive.
// CEP:STATUS complete
// CEP:FAILURE Panics when warm runs fail to terminate.
// CEP:ASSUMES Trip 3 takes the escape arm three times per run.
// CEP:COST O(instructions).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn pair_jump_target_program() -> (Program, usize, usize) {
    let p = program_from(
        "geom",
        12,
        vec![Constant::Int(0), Constant::Int(1), Constant::Int(0)],
        "LOAD_CONST r2, const0\nLOAD_CONST r1, const1\nLOAD_CONST r8, const0\n\
         LOAD_CONST r5, const2\n.inner:\nCMP r3, r0, r5, Gt\nJUMP_IF_TRUE r3, .esc\n\
         JUMP .next\n.esc:\nADD r8, r8, r1\n.next:\nSUB r0, r0, r1\nCMP r4, r0, r2, Lt\n\
         JUMP_IF_TRUE r4, .done\nJUMP .inner\n.done:\nRETURN r8\n",
    );
    let cmp_pos = find_first(&p, 0, Op::Cmp).expect("cmp pos");
    let esc_pos = find_first(&p, 0, Op::Add).expect("esc add");
    (p, cmp_pos, esc_pos)
}

/// Warms the trigger geometry so the pair is hot.
// CEP:WHAT Two trip-3 runs over the geometry program.
// CEP:WHY Real executions arm the pair while keeping semantics.
// CEP:STATUS complete
// CEP:FAILURE Panics when warm runs fail to terminate.
// CEP:ASSUMES Trip 3 takes the escape arm three times per run.
// CEP:COST O(instructions).
// CEP:EVIDENCE cargo test -p vortex-t0
pub fn pair_jump_target_warmed() -> (Interp, usize, usize) {
    let (p, cmp_pos, esc_pos) = pair_jump_target_program();
    let mut interp = Interp::new(p);
    for _ in 0..2 {
        match interp
            .run(0, &[Value::from_i64(3).expect("int")])
            .expect("warm")
        {
            Outcome::Returned(v) => assert_eq!(v.as_i64(), Some(3)),
            other => panic!("expected Returned, got {other:?}"),
        }
    }
    (interp, cmp_pos, esc_pos)
}

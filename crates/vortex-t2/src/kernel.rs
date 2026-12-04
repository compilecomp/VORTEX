// CEP:FILE crates/vortex-t2/src/kernel.rs
// CEP:WHAT The tier's built-in verification kernels as ET-SoN graphs:
//        sum (s += i over 1..=10^6), sumvar (s += (i*7)&65535 over
//        10^7 iterations), fib (iterative fib(30)), and a redundant
//        sum variant whose body carries x+0 and x*1 patterns the
//        passes actually rewrite — each with its pinned reference
//        checksum word.
// CEP:WHY "T2/T4 must work" is only provable against concrete kernels:
//        these graphs are the tier's executable test and benchmark
//        programs. Their reference words are the checksums the existing
//        UGB kernel programs produce on T0/T1 (fib 832040,
//        sum 500000500000, sumvar 327643746624), so every tier that
//        executes them must agree with the already-verified matrix.
//        fib's graph form is the iterative equivalent of the recursive
//        UGB program: the tier contract is the observational
//        equivalence of the result word (design 6.2), not instruction
//        identity. Loop convention: the latch Region is the If's true
//        arm (the body side), the exit Region is the false arm, and the
//        guard sits at the loop top reading the Phi registers.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Builders panic only on a construction invariant
//        violation (the graph must pass vortex_ir::verify; doc
//        standard 3.5), which is impossible for these fixed bodies.
// CEP:ASSUMES The documented loop convention: the latch is the If's
//        true arm (continue), the exit Region is the false arm.
// CEP:COST O(1) nodes per kernel.
// CEP:EVIDENCE cargo test -p vortex-t2; logs/tier_bench2.log
//! Verification kernel graphs with pinned reference checksums.

use vortex_ir::{verify, Builder, EffectSet, FpSet, Graph, Node, NodeId, Op, Type};

/// Trip count of the sum kernel (matches the UGB kernel bench program).
pub const SUM_N: i64 = 1_000_000;
/// Reference word of the sum kernel on T0/T1.
pub const SUM_CHECKSUM: i64 = 500_000_500_000;
/// Trip count of the sumvar kernel (matches the UGB kernel bench).
pub const SUMVAR_N: i64 = 10_000_000;
/// Reference word of the sumvar kernel on T0/T1.
pub const SUMVAR_CHECKSUM: i64 = 327_643_746_624;
/// fib argument of the reference program (fib(30)).
pub const FIB_N: i64 = 30;
/// Reference word of fib(30) on T0/T1.
pub const FIB_CHECKSUM: i64 = 832_040;
/// Trip count of the redundant-sum verification kernel (small on
/// purpose: it is a rewrite-triggering fixture, not a speed kernel).
pub const RSUM_N: i64 = 1_000;
/// Reference word of the redundant-sum kernel: sum of 1..=1000.
pub const RSUM_CHECKSUM: i64 = 500_500;

/// Inserts a control node with the given data and control edges.
// CEP:WHAT Builds a Ctrl-class node.
// CEP:WHY Regions, If, and Return do not go through the pure builder.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The node's opcode matches its implied effect set (PURE).
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t2
fn ctrl_node(b: &mut Builder, op: Op, data: Vec<NodeId>, ctrl: Vec<NodeId>) -> NodeId {
    b.insert(Node {
        op,
        ty: Type::Ctrl,
        data,
        ctrl,
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    })
}

/// Inserts an Int64 Phi hanging on a loop header.
// CEP:WHAT Builds a loop-carried Phi with placeholder backedge slots.
// CEP:WHY The step values are minted after the Phi; callers patch
//        data[1] with node_mut once the step nodes exist.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The caller patches both data slots to real producers.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t2
fn int_phi(b: &mut Builder, header: NodeId, init: NodeId) -> NodeId {
    b.insert(Node {
        op: Op::Phi,
        ty: Type::Int64,
        data: vec![init, init],
        ctrl: vec![header],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    })
}

/// Patches one data slot of an existing node.
// CEP:WHAT Writes one backedge input after the step node exists.
// CEP:WHY Phi steps reference nodes minted after the Phi itself.
// CEP:STATUS complete
// CEP:FAILURE Panics on a missing node id (builder misuse).
// CEP:ASSUMES The slot index exists.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t2
fn patch_data(b: &mut Builder, id: NodeId, slot: usize, value: NodeId) {
    if let Some(n) = b.graph.node_mut(id) {
        n.data[slot] = value;
    } else {
        panic!("patch_data on missing node {id:?}");
    }
}

/// Appends a latch Region to a header and returns the exit Region.
// CEP:WHAT Wires the two If arms: latch (true, back to the header) and
//        exit (false, falls to the Return).
// CEP:WHY The counted-loop convention: continue on true, exit on false.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The header already carries its preheader control input.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t2
fn wire_loop_arms(b: &mut Builder, header: NodeId, iff: NodeId) -> (NodeId, NodeId) {
    let latch = ctrl_node(b, Op::Region, vec![], vec![iff]);
    if let Some(n) = b.graph.node_mut(header) {
        n.ctrl.push(latch);
    }
    let exit = ctrl_node(b, Op::Region, vec![], vec![iff]);
    (latch, exit)
}

/// Asserts the finished graph passes the ET-SoN verifier.
// CEP:WHAT Runs vortex_ir::verify as the construction gate.
// CEP:WHY Every consumer of the kernels assumes Valid_IR input.
// CEP:STATUS complete
// CEP:FAILURE Panics with the typed VerifyError (doc standard 3.5).
// CEP:ASSUMES None.
// CEP:COST O(|IR|).
// CEP:EVIDENCE cargo test -p vortex-t2
fn checked(g: &Graph) -> Graph {
    if let Err(e) = verify(g) {
        panic!("kernel graph must verify: {e}");
    }
    g.clone()
}

/// Builds the sum kernel graph: s += i for i in 1..=SUM_N, while-loop
/// form (guard at the top; the body runs while i <= SUM_N).
// CEP:WHAT Two Phis (accumulator, induction variable) stepping once per
//        iteration; the guard compares the induction variable against
//        SUM_N+1, so the last iteration's updates land in the Phis
//        before the exit test fails.
// CEP:WHY The int-loop kernel at the trip count the tier matrix pins.
// CEP:STATUS complete
// CEP:FAILURE Panics on a construction invariant violation.
// CEP:ASSUMES The documented loop convention (latch = true arm).
// CEP:COST O(1) nodes.
// CEP:EVIDENCE cargo test -p vortex-t2; logs/tier_bench2.log sum rows
// CEP:ID: JIT-a483
pub fn sum_graph() -> Graph {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let pre = ctrl_node(&mut b, Op::Region, vec![], vec![start]);
    let header = ctrl_node(&mut b, Op::Region, vec![], vec![pre]);
    let zero = b.pure(Op::ConstInt(0), Type::Int64, vec![]);
    let one = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let limit = b.pure(Op::ConstInt(SUM_N + 1), Type::Int64, vec![]);
    let phi_s = int_phi(&mut b, header, zero);
    let phi_i = int_phi(&mut b, header, one);
    let s_next = b.pure(Op::IAdd, Type::Int64, vec![phi_s, phi_i]);
    let i_next = b.pure(Op::IAdd, Type::Int64, vec![phi_i, one]);
    patch_data(&mut b, phi_s, 1, s_next);
    patch_data(&mut b, phi_i, 1, i_next);
    let cond = b.pure(Op::Lt, Type::Bool, vec![phi_i, limit]);
    let iff = ctrl_node(&mut b, Op::If, vec![cond], vec![header]);
    let (_latch, exit) = wire_loop_arms(&mut b, header, iff);
    ctrl_node(&mut b, Op::Return, vec![phi_s], vec![exit]);
    checked(&b.graph)
}

/// Builds the sumvar kernel graph: s += (i*7)&65535 for i in
/// 0..SUMVAR_N, the array-free hot-loop shape of the reference program.
// CEP:WHAT The body multiplies the induction variable, masks to 16
//        bits, and accumulates; the guard compares the induction
//        variable against SUMVAR_N (10^7 iterations).
// CEP:WHY The second hot-loop kernel: multiply+mask work per iteration.
// CEP:STATUS complete
// CEP:FAILURE Panics on a construction invariant violation.
// CEP:ASSUMES The documented loop convention (latch = true arm).
// CEP:COST O(1) nodes.
// CEP:EVIDENCE cargo test -p vortex-t2; logs/tier_bench2.log sumvar rows
// CEP:ID: JIT-a484
pub fn sumvar_graph() -> Graph {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let pre = ctrl_node(&mut b, Op::Region, vec![], vec![start]);
    let header = ctrl_node(&mut b, Op::Region, vec![], vec![pre]);
    let zero = b.pure(Op::ConstInt(0), Type::Int64, vec![]);
    let one = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let seven = b.pure(Op::ConstInt(7), Type::Int64, vec![]);
    let mask = b.pure(Op::ConstInt(65_535), Type::Int64, vec![]);
    let limit = b.pure(Op::ConstInt(SUMVAR_N), Type::Int64, vec![]);
    let phi_s = int_phi(&mut b, header, zero);
    let phi_i = int_phi(&mut b, header, zero);
    let scaled = b.pure(Op::IMul, Type::Int64, vec![phi_i, seven]);
    let masked = b.pure(Op::IAnd, Type::Int64, vec![scaled, mask]);
    let s_next = b.pure(Op::IAdd, Type::Int64, vec![phi_s, masked]);
    let i_next = b.pure(Op::IAdd, Type::Int64, vec![phi_i, one]);
    patch_data(&mut b, phi_s, 1, s_next);
    patch_data(&mut b, phi_i, 1, i_next);
    let cond = b.pure(Op::Lt, Type::Bool, vec![phi_i, limit]);
    let iff = ctrl_node(&mut b, Op::If, vec![cond], vec![header]);
    let (_latch, exit) = wire_loop_arms(&mut b, header, iff);
    ctrl_node(&mut b, Op::Return, vec![phi_s], vec![exit]);
    checked(&b.graph)
}

/// Builds the fib kernel graph: the iterative equivalent of the
/// recursive reference program — (a, b) advances (b, a+b) for 29
/// iterations, so b = fib(30) = 832040 at exit.
// CEP:WHAT Three Phis (a, b, iteration count); the guard continues
//        while i < FIB_N, which runs the body exactly FIB_N-1 times.
// CEP:WHY The call-heavy reference kernel in its graph-tier form: the
//        tier contract is the result word, and the iterative body
//        exercises the same Phi/move machinery the lowering must get
//        right (a Phi step that is another Phi snapshots through a
//        temporary).
// CEP:STATUS complete
// CEP:FAILURE Panics on a construction invariant violation.
// CEP:ASSUMES The documented loop convention; fib(0)=0, fib(1)=1.
// CEP:COST O(1) nodes.
// CEP:EVIDENCE cargo test -p vortex-t2; logs/tier_bench2.log fib rows
// CEP:ID: JIT-a485
pub fn fib_graph() -> Graph {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let pre = ctrl_node(&mut b, Op::Region, vec![], vec![start]);
    let header = ctrl_node(&mut b, Op::Region, vec![], vec![pre]);
    let zero = b.pure(Op::ConstInt(0), Type::Int64, vec![]);
    let one = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let limit = b.pure(Op::ConstInt(FIB_N), Type::Int64, vec![]);
    let phi_a = int_phi(&mut b, header, zero);
    let phi_b = int_phi(&mut b, header, one);
    let phi_i = int_phi(&mut b, header, one);
    let sum = b.pure(Op::IAdd, Type::Int64, vec![phi_a, phi_b]);
    let i_next = b.pure(Op::IAdd, Type::Int64, vec![phi_i, one]);
    patch_data(&mut b, phi_a, 1, phi_b);
    patch_data(&mut b, phi_b, 1, sum);
    patch_data(&mut b, phi_i, 1, i_next);
    let cond = b.pure(Op::Lt, Type::Bool, vec![phi_i, limit]);
    let iff = ctrl_node(&mut b, Op::If, vec![cond], vec![header]);
    let (_latch, exit) = wire_loop_arms(&mut b, header, iff);
    ctrl_node(&mut b, Op::Return, vec![phi_b], vec![exit]);
    checked(&b.graph)
}

/// Builds the redundant-sum verification kernel: the sum body wrapped
/// in x+0 and x*1 patterns every graph tier's passes rewrite.
// CEP:WHAT add0 = i+0 and mul1 = add0*1 feed the accumulator; both
//        folds must preserve the reference word (this is the
//        pass-application proof kernel for the verified-semantics
//        contract).
// CEP:WHY A tier whose passes never fire on a kernel proves nothing
//        about rewrite safety; this kernel makes the T2 peephole and
//        the T4 algebraic passes rewrite inside a live loop, and the
//        evaluator plus the executors must still produce 500500.
// CEP:STATUS complete
// CEP:FAILURE Panics on a construction invariant violation.
// CEP:ASSUMES The documented loop convention (latch = true arm).
// CEP:COST O(1) nodes.
// CEP:EVIDENCE cargo test -p vortex-t2
// CEP:ID: JIT-a486
pub fn redundant_sum_graph() -> Graph {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let pre = ctrl_node(&mut b, Op::Region, vec![], vec![start]);
    let header = ctrl_node(&mut b, Op::Region, vec![], vec![pre]);
    let zero = b.pure(Op::ConstInt(0), Type::Int64, vec![]);
    let one = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let limit = b.pure(Op::ConstInt(RSUM_N + 1), Type::Int64, vec![]);
    let phi_s = int_phi(&mut b, header, zero);
    let phi_i = int_phi(&mut b, header, one);
    let add0 = b.pure(Op::IAdd, Type::Int64, vec![phi_i, zero]);
    let mul1 = b.pure(Op::IMul, Type::Int64, vec![add0, one]);
    let s_next = b.pure(Op::IAdd, Type::Int64, vec![phi_s, mul1]);
    let i_next = b.pure(Op::IAdd, Type::Int64, vec![phi_i, one]);
    patch_data(&mut b, phi_s, 1, s_next);
    patch_data(&mut b, phi_i, 1, i_next);
    let cond = b.pure(Op::Lt, Type::Bool, vec![phi_i, limit]);
    let iff = ctrl_node(&mut b, Op::If, vec![cond], vec![header]);
    let (_latch, exit) = wire_loop_arms(&mut b, header, iff);
    ctrl_node(&mut b, Op::Return, vec![phi_s], vec![exit]);
    checked(&b.graph)
}

/// The kernel graph by name ("fib", "sum", "sumvar"; the parse kernel
/// has no graph form because the reference tiers trap on it).
// CEP:WHAT Resolves a matrix kernel name to its graph form.
// CEP:WHY The bench drives the graph tiers by the same kernel names as
/// the executing tiers.
// CEP:STATUS complete
// CEP:FAILURE None for names without a graph form (parse).
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE logs/tier_bench2.log
pub fn kernel_graph(name: &str) -> Option<Graph> {
    match name {
        "fib" => Some(fib_graph()),
        "sum" => Some(sum_graph()),
        "sumvar" => Some(sumvar_graph()),
        _ => None,
    }
}

/// The pinned reference word by kernel name.
// CEP:WHAT Returns the checksum word the reference UGB program produces
///        on T0 and T1.
// CEP:WHY Executing tiers compare their result against this pin.
// CEP:STATUS complete
// CEP:FAILURE None for names without a reference (parse traps).
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE docs/audit/tier_bench.log (T0/T1 agreement rows)
pub fn kernel_checksum(name: &str) -> Option<i64> {
    match name {
        "fib" => Some(FIB_CHECKSUM),
        "sum" => Some(SUM_CHECKSUM),
        "sumvar" => Some(SUMVAR_CHECKSUM),
        _ => None,
    }
}

// CEP:FILE crates/vortex-t2/src/eval.rs
// CEP:WHAT The concrete graph evaluator: executes an analyzed kernel
//        shape on i64 values with the documented loop convention
//        (continue while the condition holds; simultaneous Phi update),
//        with a typed iteration bound.
// CEP:WHY Pass application must be verified against the tier's reference
//        words independently of the code emission path: evaluating the
//        optimized graph before and after the passes proves that fold,
//        specialization, peephole, and DCE preserved kernel semantics
//        even where the executor is not involved.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Typed ShapeError for out-of-shape graphs and for the
//        iteration bound; the evaluator never guesses a value.
// CEP:ASSUMES The graph passed vortex_ir::verify; arithmetic uses the
//        same i64 wrapping semantics as the UGB executors (kernel values
//        stay inside the NV-1 smallint window, so wrapping never fires).
// CEP:COST O(iterations x |body|); each step is one linear body sweep.
// CEP:EVIDENCE cargo test -p vortex-t2 (reference-word equality)
//! Concrete evaluation of the supported kernel shape.

use vortex_ir::{Graph, NodeId, Op};

use crate::shape::{analyze, LoopShape, ShapeError};

/// Iteration bound of the concrete evaluator (the largest kernel trip
/// count is 10^7; the bound sits far above every kernel's trip count).
pub const EVAL_ITERATION_BOUND: u64 = 1_000_000_000;

/// Evaluates a verified graph in one step: analyze, then execute.
// CEP:WHAT Runs shape analysis and concrete evaluation for a graph.
// CEP:WHY The bench and the tests verify whole graphs before and after
//        pass application through this single entry point.
// CEP:STATUS complete
// CEP:FAILURE Typed ShapeError from either stage.
// CEP:ASSUMES The graph passed vortex_ir::verify.
// CEP:COST O(iterations x |body|).
// CEP:EVIDENCE cargo test -p vortex-t2
// CEP:ID: JIT-a481
pub fn eval_graph(graph: &Graph) -> Result<i64, ShapeError> {
    let shape = analyze(graph)?;
    eval_shape(graph, &shape)
}

/// Evaluates an analyzed shape to the returned i64 word.
// CEP:WHAT Evaluates constants and the preheader once, initializes the
//        Phis from their inits, and sweeps the while-loop with the
//        guard at the top: evaluate the condition on the current Phi
//        registers, exit when it clears, otherwise compute the body and
//        apply the Phi steps simultaneously; then evaluate the exit
//        schedule and read the returned value.
// CEP:WHY This is the tier's semantics oracle: reference words
//        (fib 832040, sum 500000500000, sumvar 327643746624) must come
//        out of the graph before the passes and after every tier's
//        rewrites.
// CEP:STATUS complete
// CEP:FAILURE Typed ShapeError for missing values (an analysis bug) and
//        for the iteration bound (a non-terminating condition).
// CEP:ASSUMES The shape was produced by analyze over a verified graph.
// CEP:COST O(iterations x |body|).
// CEP:EVIDENCE cargo test -p vortex-t2
// CEP:ID: JIT-a482
pub fn eval_shape(graph: &Graph, shape: &LoopShape) -> Result<i64, ShapeError> {
    let mut vals = vec![0i64; graph.len()];
    let mut defined = vec![false; graph.len()];
    for id in &shape.consts {
        eval_step(graph, *id, &mut vals, &mut defined)?;
    }
    for id in &shape.pre_nodes {
        eval_step(graph, *id, &mut vals, &mut defined)?;
    }
    for p in &shape.phis {
        let init = value_of(&vals, &defined, p.init)?;
        vals[p.phi.0] = init;
        defined[p.phi.0] = true;
    }
    let mut iterations = 0u64;
    loop {
        iterations += 1;
        if iterations > EVAL_ITERATION_BOUND {
            return Err(ShapeError::IterationBound {
                bound: EVAL_ITERATION_BOUND,
            });
        }
        // The guard sits at the top of the loop: the condition reads
        // the current Phi registers, and a cleared condition exits with
        // the last completed iteration's values.
        eval_step(graph, shape.cond, &mut vals, &mut defined)?;
        if value_of(&vals, &defined, shape.cond)? == 0 {
            break;
        }
        for id in &shape.body_nodes {
            eval_step(graph, *id, &mut vals, &mut defined)?;
        }
        // Simultaneous Phi update: every step reads the pre-update
        // register state, then all Phis advance at once.
        let mut updates = Vec::with_capacity(shape.phis.len());
        for p in &shape.phis {
            let v = value_of(&vals, &defined, p.step)?;
            updates.push((p.phi, v));
        }
        for (phi, v) in updates {
            vals[phi.0] = v;
            defined[phi.0] = true;
        }
    }
    for id in &shape.exit_nodes {
        eval_step(graph, *id, &mut vals, &mut defined)?;
    }
    value_of(&vals, &defined, shape.ret_value)
}

/// Reads one defined value.
// CEP:WHAT Returns a node's current value.
// CEP:WHY Schedule order guarantees definitions; a read before its
//        definition is an analysis bug and must be typed, not guessed.
// CEP:STATUS complete
// CEP:FAILURE UnsupportedNode for an undefined slot.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t2
fn value_of(vals: &[i64], defined: &[bool], id: NodeId) -> Result<i64, ShapeError> {
    if !defined.get(id.0).copied().unwrap_or(false) {
        return Err(ShapeError::UnsupportedNode { node: id });
    }
    Ok(vals[id.0])
}

/// Evaluates one scheduled node into its value slot.
// CEP:WHAT Computes one pure integer operation with the same wrapping
//        semantics as the UGB executors (NOT is the bitwise complement
//        the NOT stencil implements; shifts wrap the amount mod 64 like
//        the fold oracle in vortex-opt).
// CEP:WHY One node per step keeps the evaluator a direct mirror of the
//        emitted instruction stream.
// CEP:STATUS complete
// CEP:FAILURE Typed ShapeError for unsupported opcodes or undefined
//        inputs.
// CEP:ASSUMES The node passed shape analysis.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t2
fn eval_step(
    graph: &Graph,
    id: NodeId,
    vals: &mut Vec<i64>,
    defined: &mut Vec<bool>,
) -> Result<(), ShapeError> {
    let Some(node) = graph.node(id) else {
        return Err(ShapeError::UnsupportedNode { node: id });
    };
    let read =
        |slot: NodeId, vals: &[i64], defined: &[bool]| -> Result<i64, ShapeError> {
            value_of(vals, defined, slot)
        };
    let v = match node.op {
        Op::ConstInt(c) => c,
        Op::IAdd | Op::ISub | Op::IMul | Op::IAnd | Op::IOr | Op::IXor | Op::IShl | Op::IShr
        | Op::Eq | Op::Lt => {
            let [a, b] = [node.data[0], node.data[1]];
            let (x, y) = (read(a, vals, defined)?, read(b, vals, defined)?);
            match node.op {
                Op::IAdd => x.wrapping_add(y),
                Op::ISub => x.wrapping_sub(y),
                Op::IMul => x.wrapping_mul(y),
                Op::IAnd => x & y,
                Op::IOr => x | y,
                Op::IXor => x ^ y,
                Op::IShl => x.wrapping_shl((y & 63) as u32),
                Op::IShr => x.wrapping_shr((y & 63) as u32),
                // Comparisons produce the 0/1 word the CMP stencil
                // writes into its destination register.
                Op::Eq => i64::from(x == y),
                _ => i64::from(x < y),
            }
        }
        Op::Not | Op::Identity | Op::IntCast => {
            let a = node.data[0];
            let x = read(a, vals, defined)?;
            match node.op {
                Op::Not => !x,
                // Identity and same-type IntCast pass the value through.
                _ => x,
            }
        }
        _ => return Err(ShapeError::UnsupportedNode { node: id }),
    };
    vals[id.0] = v;
    defined[id.0] = true;
    Ok(())
}

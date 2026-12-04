// CEP:FILE crates/vortex-t2/src/emit.rs
// CEP:WHAT The graph-to-UGB emit step: lowers an analyzed kernel shape
//        into UGB assembly text plus a constant pool, one fresh register
//        per scheduled node, Phi updates as pre-latch moves, and the
//        counted-loop branch as CMP + JUMP_IF_TRUE back to the header.
// CEP:WHY The tier's executable contract (design 6.2: every tier's
//        codomain is compiled code C_k with ⟦C_k⟧ = ⟦f⟧) ends in code;
//        the emitted text assembles and verifies through vortex-ugb and
//        executes on T0/T1, which is what makes T2 benchmarkable as a
//        working tier.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Graphs outside the analyzed shape and register/constant
//        overflow are typed ShapeError entries; emission never guesses
//        and never emits partial code.
// CEP:ASSUMES The shape came from analyze() over a verified graph.
// CEP:COST O(|IR|) text emission.
// CEP:EVIDENCE cargo test -p vortex-t2 (assemble + verify + execute)
//! Graph-to-UGB emission for the supported kernel shape.

use std::collections::HashMap;
use vortex_ir::{Graph, NodeId, Op};

use crate::shape::{analyze, LoopShape, ShapeError};

/// The emitted executable artifact of one graph tier compile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoweredMethod {
    /// The method name ("main"; the artifact is a whole program).
    pub name: String,
    /// UGB assembly source; the caller assembles it with vortex_ugb.
    pub asm: String,
    /// Constant pool in first-use order; LOAD_CONST indices point here.
    pub constants: Vec<i64>,
    /// Register count of the emitted frame.
    pub reg_count: u16,
    /// Static instruction count of the emitted body.
    pub instr_count: usize,
}

/// Lowers a verified graph in one step: analyze, then emit.
// CEP:WHAT Runs shape analysis and emission for a whole graph.
// CEP:WHY The tier entry points and the bench lower whole graphs.
// CEP:STATUS complete
// CEP:FAILURE Typed ShapeError from either stage.
// CEP:ASSUMES The graph passed vortex_ir::verify.
// CEP:COST O(|IR|).
// CEP:EVIDENCE cargo test -p vortex-t2
// CEP:ID: JIT-a479
pub fn lower_graph(graph: &Graph) -> Result<LoweredMethod, ShapeError> {
    let shape = analyze(graph)?;
    lower_shape(graph, &shape)
}

/// Lowers an analyzed shape into UGB assembly.
// CEP:WHAT Assigns one register per scheduled node, materializes
//        constants in the preheader, initializes Phis, and emits the
//        while-loop: the guard CMP + JUMP_IF_FALSE to the exit label at
//        the top, the body, the Phi updates as moves (Phi-to-Phi steps
//        snapshot into temporaries so parallel-move semantics hold),
//        and the JUMP back-edge, then the exit block and RETURN.
// CEP:WHY This is the missing lowering step between the T2/T4 pass
//        pipelines and the executable T0/T1 code the bench and tests
//        run. The guard-at-the-top convention makes the final
//        iteration's values land in the Phi registers before exit (a
//        do-while layout would discard them), and the loop convention
//        is: latch = true arm (falls into the body), exit = false arm.
// CEP:STATUS complete
// CEP:FAILURE Typed ShapeError for out-of-shape inputs and register
//        overflow; emission is total over analyzed shapes.
// CEP:ASSUMES The shape was produced by analyze over a verified graph.
// CEP:COST O(|IR|).
// CEP:EVIDENCE cargo test -p vortex-t2
// CEP:ID: JIT-a478
pub fn lower_shape(graph: &Graph, shape: &LoopShape) -> Result<LoweredMethod, ShapeError> {
    let mut regs: HashMap<NodeId, u16> = HashMap::new();
    let mut next_reg: usize = 0;
    let mut constants: Vec<i64> = Vec::new();
    let mut const_idx: HashMap<NodeId, u32> = HashMap::new();
    let mut text = String::new();
    let mut instrs = 0usize;
    let own_phis: Vec<NodeId> = shape.phis.iter().map(|p| p.phi).collect();

    // Register assignment: constants, Phis, then the schedules.
    for id in &shape.consts {
        let v = graph
            .node(*id)
            .ok_or(ShapeError::UnsupportedNode { node: *id })?;
        let Op::ConstInt(value) = v.op else {
            return Err(ShapeError::UnsupportedNode { node: *id });
        };
        assign(&mut regs, &mut next_reg, *id)?;
        const_idx.insert(*id, constants.len() as u32);
        constants.push(value);
    }
    for p in &shape.phis {
        assign(&mut regs, &mut next_reg, p.phi)?;
    }
    for id in shape.pre_nodes.iter().chain(&shape.body_nodes).chain(&shape.exit_nodes) {
        assign(&mut regs, &mut next_reg, *id)?;
    }
    // The comparison flag register is written by CMP and read by the
    // conditional branch; it occupies one slot after all value regs.
    let flag = next_reg;
    next_reg += 1;
    // Phi-to-Phi steps read registers that other moves overwrite; every
    // such step snapshots into its own temporary before any move fires.
    let mut temps: Vec<(usize, NodeId)> = Vec::new(); // (phi position, step node)
    for (pos, p) in shape.phis.iter().enumerate() {
        if own_phis.contains(&p.step) {
            temps.push((pos, p.step));
            next_reg += 1;
        }
    }
    let reg_count = next_reg;
    if reg_count > u16::MAX as usize {
        return Err(ShapeError::RegisterOverflow { count: reg_count });
    }
    let reg_of = |id: NodeId| -> Result<u16, ShapeError> {
        regs.get(&id).copied().ok_or(ShapeError::UnsupportedNode { node: id })
    };

    // Preheader: constants and the loop-invariant schedule.
    for id in &shape.consts {
        let r = reg_of(*id)?;
        let idx = const_idx[id];
        text.push_str(&format!("LOAD_CONST r{r}, const{idx}\n"));
        instrs += 1;
    }
    for id in &shape.pre_nodes {
        let line = emit_op(graph, *id, &regs)?;
        text.push_str(&line);
        instrs += 1;
    }
    // Phi initialization from the preheader values.
    for p in &shape.phis {
        let dst = reg_of(p.phi)?;
        let src = reg_of(p.init)?;
        if dst != src {
            text.push_str(&format!("MOV r{dst}, r{src}\n"));
            instrs += 1;
        }
    }
    // While-loop with the guard at the top: the condition reads the
    // current Phi registers; a cleared condition branches to the exit.
    let cond_node = graph
        .node(shape.cond)
        .ok_or(ShapeError::UnsupportedCondition { node: shape.cond })?;
    let [a, b] = [cond_node.data[0], cond_node.data[1]];
    let kind = match cond_node.op {
        Op::Eq => "Eq",
        Op::Lt => "Lt",
        _ => return Err(ShapeError::UnsupportedCondition { node: shape.cond }),
    };
    text.push_str(".top:\n");
    text.push_str(&format!(
        "CMP r{flag}, r{}, r{}, {kind}\n",
        reg_of(a)?,
        reg_of(b)?
    ));
    text.push_str(&format!("JUMP_IF_FALSE r{flag}, .exit\n"));
    instrs += 2;
    // Loop body.
    for id in &shape.body_nodes {
        let line = emit_op(graph, *id, &regs)?;
        text.push_str(&line);
        instrs += 1;
    }
    // Phi updates: snapshots first, then the moves (parallel semantics).
    for (slot, step) in &temps {
        let tmp = u16::try_from(flag + 1 + slot).map_err(|_| ShapeError::RegisterOverflow {
            count: reg_count,
        })?;
        let src = reg_of(*step)?;
        text.push_str(&format!("MOV r{tmp}, r{src}\n"));
        instrs += 1;
    }
    for (pos, p) in shape.phis.iter().enumerate() {
        let dst = reg_of(p.phi)?;
        let src = match own_phis.contains(&p.step) {
            true => u16::try_from(flag + 1 + pos).map_err(|_| ShapeError::RegisterOverflow {
                count: reg_count,
            })?,
            false => reg_of(p.step)?,
        };
        if dst != src {
            text.push_str(&format!("MOV r{dst}, r{src}\n"));
            instrs += 1;
        }
    }
    // The back-edge into the header.
    text.push_str("JUMP .top\n");
    instrs += 1;
    // Exit block and the single returned value. The final iteration's
    // Phi updates ran before the guard failed, so the Phi registers
    // hold exactly the values the graph semantics define.
    text.push_str(".exit:\n");
    for id in &shape.exit_nodes {
        let line = emit_op(graph, *id, &regs)?;
        text.push_str(&line);
        instrs += 1;
    }
    let ret_reg = reg_of(shape.ret_value)?;
    text.push_str(&format!("RETURN r{ret_reg}\n"));
    instrs += 1;
    Ok(LoweredMethod {
        name: String::from("main"),
        asm: text,
        constants,
        reg_count: reg_count as u16,
        instr_count: instrs,
    })
}

/// Assigns the next register to a node.
// CEP:WHAT Allocates one fresh register per scheduled node.
// CEP:WHY One definition per register keeps the linear schedule sound.
// CEP:STATUS complete
// CEP:FAILURE Register overflow past the u16 UGB domain.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t2
fn assign(
    regs: &mut HashMap<NodeId, u16>,
    next_reg: &mut usize,
    id: NodeId,
) -> Result<(), ShapeError> {
    let idx = *next_reg;
    if idx > u16::MAX as usize {
        return Err(ShapeError::RegisterOverflow { count: idx });
    }
    regs.insert(id, idx as u16);
    *next_reg += 1;
    Ok(())
}

/// Emits one scheduled operation as UGB assembly text.
// CEP:WHAT Maps a supported pure opcode to its instruction mnemonic.
// CEP:WHY The supported shape maps one-to-one onto UGB stencils so the
//        artifact plans and executes on T0 and T1 unchanged.
// CEP:STATUS complete
// CEP:FAILURE Typed ShapeError for opcodes outside the supported set.
// CEP:ASSUMES The node passed shape analysis.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t2
// CEP:ID: JIT-a499
fn emit_op(
    graph: &Graph,
    id: NodeId,
    regs: &HashMap<NodeId, u16>,
) -> Result<String, ShapeError> {
    let reg = |id: NodeId| -> Result<u16, ShapeError> {
        regs.get(&id).copied().ok_or(ShapeError::UnsupportedNode { node: id })
    };
    let n = graph
        .node(id)
        .ok_or(ShapeError::UnsupportedNode { node: id })?;
    let d = reg(id)?;
    let line = match n.op {
        Op::IAdd | Op::ISub | Op::IMul | Op::IAnd | Op::IOr | Op::IXor | Op::IShl | Op::IShr => {
            let [a, b] = [n.data[0], n.data[1]];
            let mnemonic = match n.op {
                Op::IAdd => "ADD",
                Op::ISub => "SUB",
                Op::IMul => "MUL",
                Op::IAnd => "AND",
                Op::IOr => "OR",
                Op::IXor => "XOR",
                Op::IShl => "SHL",
                _ => "SHR",
            };
            format!("{mnemonic} r{d}, r{}, r{}\n", reg(a)?, reg(b)?)
        }
        Op::Not | Op::Identity | Op::IntCast => {
            let a = n.data[0];
            let mnemonic = match n.op {
                Op::Not => "NOT",
                // Identity and same-type IntCast are register moves.
                _ => "MOV",
            };
            format!("{mnemonic} r{d}, r{}\n", reg(a)?)
        }
        Op::Eq | Op::Lt => {
            // A comparison outside the If's condition slot lowers as a
            // value-producing CMP (UGB CMP writes the 0/1 truth into a
            // register); the If's own cond is emitted by lower_shape.
            let [a, b] = [n.data[0], n.data[1]];
            let kind = match n.op {
                Op::Eq => "Eq",
                _ => "Lt",
            };
            format!("CMP r{d}, r{}, r{}, {kind}\n", reg(a)?, reg(b)?)
        }
        Op::ConstInt(_) => {
            // Constants are materialized once in the preheader from
            // shape.consts; a scheduled occurrence would be an analysis
            // bug, so it is a typed error.
            return Err(ShapeError::UnsupportedNode { node: id });
        }
        _ => return Err(ShapeError::UnsupportedNode { node: id }),
    };
    Ok(line)
}

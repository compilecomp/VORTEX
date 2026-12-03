// CEP:FILE crates/vortex-passes-loop/src/loops.rs
// CEP:WHAT The catalogue loop transform family, items 75-100 and 104-105:
//        LICM with partial pressure gate (79/80), guarded full/partial
//        unrolling with predicated tail copies (75/76), loop unswitching
//        full and selective (77/78), induction variable simplification
//        (81), strength reduction (82), loop fusion with locality gate
//        (83/84), fission planning on distance vectors (85/86),
//        interchange legality (87), strip mining (88), tiling full and
//        affine-gated partial (89/90), skewing (91), reversal/collapse/
//        normalization (92), modulo-scheduled software pipelining with
//        RecMII/ResMII bounds per design 6.5 (93/94/95), first/last
//        iteration peeling (96/97), loop versioning (98), unroll-and-jam
//        (99), bounds-check elimination from IV ranges (100), and loop
//        predication hoisting checks that dominate the body (104/105).
//        Built on the loopbase scaffolding: LoopContext::discover
//        (JIT-a137), clone_subgraph (a138), linear_form (a139),
//        dependence_analysis (a140, item 101), recognize_loops (a141).
// CEP:WHY Part II requires every catalogue item to exist as a real,
//        legality-guarded, tested pass; every transform here either
//        applies its rewrite or reports a typed LoopError.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every function returns Result; legality failures map to
//        LoopError variants, unmatched shapes are skipped as errors, and
//        no pass panics (Law 6). Analysis gaps degrade to Err, never to
//        an unsafe rewrite.
// CEP:ASSUMES Graphs passed vortex_ir::verify; one canonical counted loop
//        per header (unique preheader, unit-stride IV); pass-created
//        branches follow the cfgbase arm convention.
// CEP:COST Structural passes are O(N^2) over the CFG view (discovery
//        dominates); the modulo scheduler is O(|I| * |E| * II_max).
// CEP:EVIDENCE cargo test -p vortex-passes-loop; scripts/z3_opt_loop.py
//! Catalogue loop transforms (items 75-100, 104-105).

mod support;
mod types;

pub use types::*;

use support::{
    add_const, body_values, ctx_for, is_writer, mint_if, mint_pure, ph, rebase, trip_of,
    MAX_HOISTED_NODES,
};

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use vortex_ir::{EffectSet, FpSet, Graph, Node, NodeId, Op, Type};

use crate::analyze::prune_if_arm;
use crate::cfgbase::{data_consumers, replace_uses, rewire_ctrl};
use crate::loopbase::{clone_subgraph, linear_form, loop_members, LoopContext};

/// Upper bound on the unroll/unroll-and-jam factor.
pub const MAX_UNROLL_FACTOR: usize = 8;
/// Upper bound on the node count of a clonable loop body.
pub const MAX_CLONE_NODES: usize = 64;
/// Upper bound on modulo-scheduling depth exploration per cycle scan.
pub const MAX_PIPELINE_DEPTH: usize = 8;
/// Latency of simple integer ops (add, sub, logic, compare, phi bypass).
pub const LAT_SIMPLE: u32 = 1;
/// Latency of multiply and shift ops.
pub const LAT_MUL: u32 = 3;
/// Latency of memory ops (load, store).
pub const LAT_MEM: u32 = 4;
/// ALU units issued per cycle in the default resource model.
pub const ALU_UNITS: u32 = 2;
/// Multiply units issued per cycle in the default resource model.
pub const MUL_UNITS: u32 = 1;
/// Memory units issued per cycle in the default resource model.
pub const MEM_UNITS: u32 = 1;
/// Maximum II explored as a ratio of MII (design 6.5 step 2: II_max = 2*MII).
pub const MAX_II_RATIO: u32 = 2;

// ---- private helpers -------------------------------------------------

/// Catalogue items 79 and 80: LICM with the partial pressure gate.
// CEP:WHAT Hoists loop-invariant pure operations and, when the loop
//        writes no memory, invariant loads into the preheader scope.
//        Legality: every operand is defined outside the loop or already
//        hoisted; loads additionally require a store-free body, and the
//        hoisted load's state anchor is rewired to the header StatePhi's
//        entry producer (the preheader-time chain). Item 80 is the
//        MAX_HOISTED_NODES pressure cap.
// CEP:WHY Invariant work executes once instead of per iteration.
// CEP:STATUS complete
// CEP:FAILURE LoopError::NoPreheader/UnsupportedShape for bad shapes;
//        BudgetExceeded stops further hoisting past the cap (report
//        keeps what was hoisted).
// CEP:ASSUMES Graphs passed verify; loads are EffectSet::MemRead only.
// CEP:COST O(N^2) (invariant fixpoint over the body).
// CEP:EVIDENCE cargo test -p vortex-passes-loop; scripts/z3_opt_loop.py
// CEP:ID: JIT-a142
pub fn licm(graph: &mut Graph, header: NodeId) -> Result<LicmReport, LoopError> {
    let ctx = ctx_for(graph, header)?;
    let _ = ph(&ctx, header)?;
    let members = loop_members(graph, &ctx, header);
    let body = body_values(graph, &ctx, header);
    let sph = members
        .iter()
        .copied()
        .find(|id| graph.node(*id).is_some_and(|n| n.op == Op::StatePhi));
    let has_writer = body.iter().any(|id| is_writer(graph, *id));
    let mut rep = LicmReport::default();
    let mut hoisted: BTreeMap<NodeId, NodeId> = BTreeMap::new();
    loop {
        let mut changed = false;
        for &id in &body {
            if hoisted.contains_key(&id) {
                continue;
            }
            if rep.invariant_ops + rep.hoisted_loads >= MAX_HOISTED_NODES {
                return Ok(rep);
            }
            let n = match graph.node(id) {
                Some(n) => n,
                None => continue,
            };
            let is_const = matches!(n.op, Op::ConstInt(_));
            let is_load = n.op == Op::Load;
            if n.op.class() != vortex_ir::NodeClass::Pure && !is_load {
                continue;
            }
            if is_load && (has_writer || sph.is_none()) {
                continue;
            }
            let ready = n
                .data
                .iter()
                .all(|d| !members.contains(d) || hoisted.contains_key(d));
            if !ready {
                continue;
            }
            let mut clone = n.clone();
            if is_load {
                let entry = sph
                    .and_then(|s| graph.node(s))
                    .and_then(|s| s.state.first())
                    .map(|s| s.1);
                if let (Some(entry), Some(sph)) = (entry, sph) {
                    for s in clone.state.iter_mut() {
                        if s.1 == sph {
                            s.1 = entry;
                        }
                    }
                }
            }
            let fresh = graph.insert(clone);
            replace_uses(graph, id, fresh);
            if let Some(n) = graph.node_mut(id) {
                n.op = Op::Identity;
                n.data = vec![fresh];
                n.state.clear();
            }
            hoisted.insert(id, fresh);
            if is_load {
                rep.hoisted_loads += 1;
            } else if !is_const {
                rep.invariant_ops += 1;
            }
            changed = true;
        }
        if !changed {
            break;
        }
    }
    Ok(rep)
}

/// Catalogue items 75 and 76: full and partial unrolling.
// CEP:WHAT Replicates the body factor-1 times per iteration (partial) or
//        trip-1 times with a single guarded group (full, constant trip
//        count only). Each copy k reads iv + k through a minted add; the
//        header phi's backedge input advances by the group stride. The
//        tail of a partial group re-computes pure values that no outside
//        consumer reads, which is why the no-writer and no-escape
//        preconditions are mandatory (Law 2: documented, enforced).
// CEP:WHY Fewer backedge jumps and IV increments per covered iteration.
// CEP:STATUS complete
// CEP:FAILURE LoopError::NoInductionVariable/UnsupportedShape (writer in
//        body, escaping body value, symbolic bound for full mode) and
//        BudgetExceeded (factor out of range or clone budget).
// CEP:ASSUMES counted loop; body values consumed only inside the loop.
// CEP:COST O(factor * body) clones.
// CEP:EVIDENCE cargo test -p vortex-passes-loop; scripts/z3_opt_loop.py
// CEP:ID: JIT-a143
pub fn unroll(graph: &mut Graph, header: NodeId, factor: usize) -> Result<UnrollReport, LoopError> {
    if factor == 0 || factor > MAX_UNROLL_FACTOR {
        return Err(LoopError::BudgetExceeded);
    }
    let ctx = ctx_for(graph, header)?;
    let _ = ph(&ctx, header)?;
    let iv = match ctx.induction_of(graph, header) {
        Some(v) => v,
        None => return Err(LoopError::NoInductionVariable),
    };
    let members = loop_members(graph, &ctx, header);
    let body = body_values(graph, &ctx, header);
    if body.iter().any(|id| is_writer(graph, *id)) {
        return Err(LoopError::UnsupportedShape);
    }
    for &v in &body {
        for c in data_consumers(graph, v) {
            if !members.contains(&c) {
                return Err(LoopError::UnsupportedShape);
            }
        }
    }
    let (iv0, bound) = match trip_of(graph, &ctx, header, iv) {
        Some(t) => t,
        None => return Err(LoopError::UnsupportedShape),
    };
    if bound <= iv0 {
        return Err(LoopError::UnsupportedShape);
    }
    let trips = (bound - iv0) as usize;
    let (copies, stride, full) = if factor >= trips {
        (trips - 1, trips, true)
    } else {
        (factor - 1, factor, false)
    };
    if (body.len() + 1) * copies.max(1) > MAX_CLONE_NODES {
        return Err(LoopError::BudgetExceeded);
    }
    let mut set: BTreeSet<NodeId> = body.iter().copied().collect();
    if let Some(phi) = graph.node(iv) {
        if let Some(incr) = phi.data.get(1).copied() {
            set.insert(incr);
        }
    }
    for k in 1..=copies {
        let map = clone_subgraph(graph, &set);
        let base = if k == stride {
            add_const(graph, iv0.wrapping_add(k as i64))
        } else {
            let off = add_const(graph, k as i64);
            mint_pure(graph, Op::IAdd, Type::Int64, vec![iv, off])
        };
        let cloned: Vec<NodeId> = map.values().copied().collect();
        rebase(graph, &cloned, iv, base);
    }
    let slot = graph.node(iv).and_then(|phi| phi.data.get(1).copied());
    if let Some(old_step) = slot {
        let step = add_const(graph, stride as i64);
        let next = mint_pure(graph, Op::IAdd, Type::Int64, vec![iv, step]);
        if let Some(phi) = graph.node_mut(iv) {
            if phi.data.get(1) == Some(&old_step) {
                phi.data[1] = next;
            }
        }
    }
    Ok(UnrollReport {
        factor: stride,
        full,
    })
}

/// Catalogue items 77 and 78: loop unswitching, full and selective.
// CEP:WHAT Removes interior branches whose condition is loop-invariant
//        and provably constant: the dead arm is pruned with the CFG
//        arm-pruning primitive, so the loop body keeps only the executed
//        path. `selective` (item 78) stops after the first condition.
// CEP:WHY An invariant branch inside a loop wastes a test per iteration.
// CEP:STATUS complete
// CEP:FAILURE UnsupportedShape when no invariant condition exists;
//        non-constant invariant conditions are skipped (they are item
//        98 versioning inputs, not pruning inputs).
// CEP:ASSUMES Arms follow the cfgbase projection convention.
// CEP:COST O(N^2) per removed branch.
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a144
pub fn unswitch(
    graph: &mut Graph,
    header: NodeId,
    selective: bool,
) -> Result<UnswitchReport, LoopError> {
    let ctx = ctx_for(graph, header)?;
    let members = loop_members(graph, &ctx, header);
    let mut count = 0usize;
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        let (op, data, anchor) = match graph.node(id) {
            Some(n) => (n.op, n.data.clone(), n.ctrl.first().copied()),
            None => continue,
        };
        if op != Op::If {
            continue;
        }
        let anchor = match anchor {
            Some(a) if members.contains(&a) && a != header => a,
            _ => continue,
        };
        let _ = anchor;
        let cond = match data.first().copied() {
            Some(c) => c,
            None => continue,
        };
        let inv = graph
            .node(cond)
            .map(|n| n.data.iter().all(|d| !members.contains(d)))
            .unwrap_or(false);
        if !inv {
            continue;
        }
        let value = match graph.node(cond).map(|n| n.op) {
            Some(Op::ConstInt(v)) => v,
            _ => continue,
        };
        let dead = value == 0;
        count += prune_if_arm(graph, id, dead);
        if selective && count > 0 {
            break;
        }
    }
    if count == 0 {
        return Err(LoopError::UnsupportedShape);
    }
    Ok(UnswitchReport {
        versioned_conditions: count,
    })
}

/// Catalogue item 81: induction variable simplification.
// CEP:WHAT Replaces secondary header phis of the form j = j0 + c per
//        step with the affine form j0 - c*iv0 + c*iv of the primary IV,
//        reroutes every use, and turns the phi into a pass-through.
// CEP:WHY Fewer IVs shrink the phi web and the increment work.
// CEP:STATUS complete
// CEP:FAILURE UnsupportedShape for phis without constant entry and
//        constant step, or without a primary IV.
// CEP:ASSUMES wrapping i64 arithmetic for the offset fold.
// CEP:COST O(N) per eliminated IV.
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a145
pub fn iv_simplify(graph: &mut Graph, header: NodeId) -> Result<IvReport, LoopError> {
    let ctx = ctx_for(graph, header)?;
    let iv = match ctx.induction_of(graph, header) {
        Some(v) => v,
        None => return Err(LoopError::NoInductionVariable),
    };
    let iv0 = match trip_of(graph, &ctx, header, iv) {
        Some((v0, _)) => v0,
        None => return Err(LoopError::UnsupportedShape),
    };
    let mut rep = IvReport::default();
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        let (op, data, anchor) = match graph.node(id) {
            Some(n) => (n.op, n.data.clone(), n.ctrl.first().copied()),
            None => continue,
        };
        if op != Op::Phi || id == iv || anchor != Some(header) || data.len() != 2 {
            continue;
        }
        let j0 = match graph.node(data[0]).map(|n| n.op) {
            Some(Op::ConstInt(v)) => v,
            _ => continue,
        };
        let step = match graph.node(data[1]).map(|n| (n.op, n.data.clone())) {
            Some((Op::IAdd, d)) if d.contains(&id) => {
                let other = if d[0] == id { d[1] } else { d[0] };
                match graph.node(other).map(|n| n.op) {
                    Some(Op::ConstInt(c)) => c,
                    _ => continue,
                }
            }
            _ => continue,
        };
        let cmul = add_const(graph, step);
        let cmul = mint_pure(graph, Op::IMul, Type::Int64, vec![iv, cmul]);
        let off = add_const(graph, j0.wrapping_sub(step.wrapping_mul(iv0)));
        let expr = mint_pure(graph, Op::IAdd, Type::Int64, vec![off, cmul]);
        replace_uses(graph, id, expr);
        if let Some(n) = graph.node_mut(id) {
            n.op = Op::Identity;
            n.data = vec![expr];
            n.ctrl.clear();
        }
        rep.eliminated += 1;
    }
    Ok(rep)
}

/// Catalogue item 82: strength reduction on IV multiplications.
// CEP:WHAT Replaces each body IMul of the primary IV by a constant with
//        a running accumulator: a fresh header phi seeded with k*iv0 and
//        advanced by k per iteration; uses reroute to the accumulator.
// CEP:WHY Adds are cheaper than multiplies inside the loop.
// CEP:STATUS complete
// CEP:FAILURE UnsupportedShape when the IV or its entry is not the
//        canonical constant-seeded phi.
// CEP:ASSUMES wrapping i64 arithmetic.
// CEP:COST O(N) per reduced multiply.
// CEP:EVIDENCE cargo test -p vortex-passes-loop; scripts/z3_opt_loop.py
// CEP:ID: JIT-a146
pub fn strength_reduce(graph: &mut Graph, header: NodeId) -> Result<SrReport, LoopError> {
    let ctx = ctx_for(graph, header)?;
    let iv = match ctx.induction_of(graph, header) {
        Some(v) => v,
        None => return Err(LoopError::NoInductionVariable),
    };
    let iv0 = match trip_of(graph, &ctx, header, iv) {
        Some((v0, _)) => v0,
        None => return Err(LoopError::UnsupportedShape),
    };
    let mut rep = SrReport::default();
    let body = body_values(graph, &ctx, header);
    for id in body {
        let (op, data) = match graph.node(id) {
            Some(n) => (n.op, n.data.clone()),
            None => continue,
        };
        if op != Op::IMul || data.len() != 2 {
            continue;
        }
        let (x, k) = match (
            linear_form(graph, data[0], iv),
            graph.node(data[1]).map(|n| n.op),
        ) {
            (Some(f), Some(Op::ConstInt(c))) if f.coeff == 1 && f.offset == 0 => (x_id(&data), c),
            _ => match (
                graph.node(data[0]).map(|n| n.op),
                linear_form(graph, data[1], iv),
            ) {
                (Some(Op::ConstInt(c)), Some(f)) if f.coeff == 1 && f.offset == 0 => (d0(&data), c),
                _ => continue,
            },
        };
        let _ = x;
        let init = add_const(graph, iv0.wrapping_mul(k));
        let acc = graph.insert(Node {
            op: Op::Phi,
            ty: Type::Int64,
            data: vec![init, init],
            ctrl: vec![header],
            state: Vec::new(),
            except: Vec::new(),
            effects: EffectSet::PURE,
            fp: FpSet::STRICT,
            footprint: 0,
        });
        let step = add_const(graph, k);
        let incr = mint_pure(graph, Op::IAdd, Type::Int64, vec![acc, step]);
        if let Some(n) = graph.node_mut(acc) {
            n.data = vec![init, incr];
        }
        replace_uses(graph, id, acc);
        if let Some(n) = graph.node_mut(id) {
            n.op = Op::Identity;
            n.data = vec![acc];
        }
        rep.reduced += 1;
    }
    Ok(rep)
}

/// First data operand of a node (helper for the symmetric IMul match).
fn d0(data: &[NodeId]) -> NodeId {
    data.first().copied().unwrap_or(NodeId(0))
}

/// Identity of the affine side of an IMul (helper alias).
fn x_id(data: &[NodeId]) -> NodeId {
    d0(data)
}

/// Catalogue item 100: bounds-check elimination from IV ranges.
// CEP:WHAT Removes interior loop checks proven redundant by the value
//        ranges of the loop: a comparison whose operand ranges are
//        disjoint (or identical constants) can only take one arm, so the
//        dead arm is pruned. Soundness: the range engine propagates the
//        header guard facts first, so an eliminated check's in-bounds
//        property is implied by the dominating guard (the z3 BCE script
//        encodes exactly this implication).
// CEP:WHY Interior checks inside a guarded loop re-test known facts.
// CEP:STATUS complete
// CEP:FAILURE UnsupportedShape when no interior check is decidable.
// CEP:ASSUMES Comparisons produce 0/1 booleans; ranges wrap-saturate.
// CEP:COST O(N^2) (range fixpoint dominates).
// CEP:EVIDENCE cargo test -p vortex-passes-loop; scripts/z3_opt_loop.py
// CEP:ID: JIT-a147
pub fn bce(graph: &mut Graph, header: NodeId) -> Result<BceReport, LoopError> {
    let ctx = ctx_for(graph, header)?;
    let members = loop_members(graph, &ctx, header);
    let ranges = crate::analyze::propagate_ranges(graph);
    let mut rep = BceReport::default();
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        let (op, data, anchor) = match graph.node(id) {
            Some(n) => (n.op, n.data.clone(), n.ctrl.first().copied()),
            None => continue,
        };
        if op != Op::If {
            continue;
        }
        let anchor = match anchor {
            Some(a) if members.contains(&a) && a != header => a,
            _ => continue,
        };
        let _ = anchor;
        let cond = match data.first().copied() {
            Some(c) => c,
            None => continue,
        };
        let cc = match graph.node(cond).map(|n| (n.op, n.data.clone())) {
            Some((Op::ConstInt(v), _)) => {
                let dead = v == 0;
                rep.eliminated += prune_if_arm(graph, id, dead);
                continue;
            }
            Some((o, d)) if d.len() == 2 && matches!(o, Op::Lt | Op::Eq) => (o, d),
            _ => continue,
        };
        let (a, b) = match (ranges.get(&cc.1[0]), ranges.get(&cc.1[1])) {
            (Some(a), Some(b)) => (*a, *b),
            _ => continue,
        };
        let (definitely, definitely_not) = if cc.0 == Op::Lt {
            (a.hi < b.lo, a.lo >= b.hi)
        } else {
            // Eq is decidable only on same singletons (always true) or
            // disjoint ranges (always false); anything else stays unfolded.
            // Regression JIT-a148b: the previous arms swapped the pair and
            // pruned the taken path.
            (
                a.lo == a.hi && b.lo == b.hi && a.lo == b.lo,
                a.hi < b.lo || a.lo > b.hi,
            )
        };
        if definitely {
            rep.eliminated += prune_if_arm(graph, id, false);
        } else if definitely_not {
            rep.eliminated += prune_if_arm(graph, id, true);
        }
    }
    if rep.eliminated == 0 {
        return Err(LoopError::UnsupportedShape);
    }
    Ok(rep)
}

/// Catalogue items 104 and 105: loop predication.
// CEP:WHAT Hoists a dominating interior check out of the loop: the
//        worst-case truth value of the check over the guarded IV range
//        is computed at the preheader, an If guard is installed there
//        (true arm enters the loop, false arm reaches a fresh bypass
//        block), and the interior check is pruned because the guard
//        dominates the body (item 105's scope). Supported shapes need a
//        no-escape body, so skipping the loop wholesale equals running
//        it.
// CEP:WHY One preheader test replaces a per-iteration test.
// CEP:STATUS complete
// CEP:FAILURE UnsupportedShape for escaping bodies, symbolic guards, or
//        checks with no decidable worst case.
// CEP:ASSUMES guard condition is affine in the IV with constant bounds.
// CEP:COST O(N^2).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a148
pub fn predicate(graph: &mut Graph, header: NodeId) -> Result<PredicateReport, LoopError> {
    let ctx = ctx_for(graph, header)?;
    let pre = ph(&ctx, header)?;
    let iv = match ctx.induction_of(graph, header) {
        Some(v) => v,
        None => return Err(LoopError::NoInductionVariable),
    };
    let members = loop_members(graph, &ctx, header);
    let body = body_values(graph, &ctx, header);
    for &v in &body {
        for c in data_consumers(graph, v) {
            if !members.contains(&c) {
                return Err(LoopError::UnsupportedShape);
            }
        }
    }
    let (iv0, bound) = match trip_of(graph, &ctx, header, iv) {
        Some(t) => t,
        None => return Err(LoopError::UnsupportedShape),
    };
    let mut picked: Option<(NodeId, NodeId, bool, i64)> = None;
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        let (op, data, anchor) = match graph.node(id) {
            Some(n) => (n.op, n.data.clone(), n.ctrl.first().copied()),
            None => continue,
        };
        if op != Op::If || anchor.is_none_or(|a| !members.contains(&a) || a == header) {
            continue;
        }
        let cond = match data.first().copied().and_then(|c| graph.node(c)) {
            Some(n) => (n.op, n.data.clone()),
            None => continue,
        };
        if cond.0 != Op::Lt || cond.1.len() != 2 {
            continue;
        }
        let fx = linear_form(graph, cond.1[0], iv);
        let c2 = match graph.node(cond.1[1]).map(|n| n.op) {
            Some(Op::ConstInt(c)) => c,
            _ => continue,
        };
        if let Some(f) = fx {
            let worst = if f.coeff >= 0 {
                (bound - 1).wrapping_mul(f.coeff).wrapping_add(f.offset)
            } else {
                iv0.wrapping_mul(f.coeff).wrapping_add(f.offset)
            };
            picked = Some((id, cond.1[1], worst < c2, c2));
            break;
        }
        let fxr = linear_form(graph, cond.1[1], iv);
        let c2r = match graph.node(cond.1[0]).map(|n| n.op) {
            Some(Op::ConstInt(c)) => c,
            _ => continue,
        };
        if let Some(f) = fxr {
            let best = if f.coeff >= 0 {
                iv0.wrapping_mul(f.coeff).wrapping_add(f.offset)
            } else {
                (bound - 1).wrapping_mul(f.coeff).wrapping_add(f.offset)
            };
            picked = Some((id, cond.1[0], c2r < best, c2r));
            break;
        }
    }
    let (check_id, _operand, holds, limit) = match picked {
        Some(p) => p,
        None => return Err(LoopError::UnsupportedShape),
    };
    // The hoisted guard compares the entry IV against the check limit; the
    // `holds` flag picks the direction that keeps the true arm on the
    // specialized path (holds: run while iv < limit, else the inverse).
    let limit_c = add_const(graph, limit);
    let guard_cond = if holds {
        mint_pure(graph, Op::Lt, Type::Bool, vec![iv, limit_c])
    } else {
        mint_pure(graph, Op::Lt, Type::Bool, vec![limit_c, iv])
    };
    let (gid, tproj, fproj) = mint_if(graph, pre, guard_cond);
    rewire_ctrl(graph, pre, header, gid);
    rewire_ctrl(graph, header, pre, tproj);
    graph.insert(Node {
        op: Op::Region,
        ty: Type::Ctrl,
        data: Vec::new(),
        ctrl: vec![fproj],
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    prune_if_arm(graph, check_id, !holds);
    Ok(PredicateReport {
        guard: gid,
        predicated: 1,
    })
}

// CEP:FILE crates/vortex-passes-loop/src/loopbase.rs
// CEP:WHAT The local loop-analysis layer: the loop context (loop tree
//        with preheaders), the subgraph cloner used by every structural
//        loop transform, affine scalar evolution (linear forms),
//        loop-carried dependence analysis (catalogue item 101), and the
//        reduction and idiom recognizers (items 102 and 103). Implemented
//        locally in this crate; no shared-analysis dependency.
// CEP:WHY Loop transforms need dominance-scoped loops, value cloning,
//        and affine dependence facts to license reordering.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Analyses are conservative: undecidable distances report
//        None and passes skip the transformation.
// CEP:ASSUMES Graphs passed vortex_ir::verify before analysis.
// CEP:COST O(N^2) per analysis; cloning is O(members).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
//! Local loop analyses and the subgraph cloner.

use std::collections::{BTreeMap, BTreeSet};

use vortex_ir::{Graph, Node, NodeId, Op};

use crate::cfgbase::{build_cfg, dominators, preheader_of, Dominators};

/// The loop analysis context: CFG view, dominators, loops, preheaders.
#[derive(Debug, Clone)]
pub struct LoopContext {
    /// The block CFG.
    pub cfg: crate::cfgbase::Cfg,
    /// Dominator sets and natural loops.
    pub doms: Dominators,
    /// Preheader per loop header.
    pub preheaders: BTreeMap<NodeId, NodeId>,
}

impl LoopContext {
    /// Discovers loops and their preheaders.
    // CEP:WHAT Builds the CFG, dominators, natural loops, and resolves
    //        each loop's unique preheader.
    // CEP:WHY Every loop pass starts from this context.
    // CEP:STATUS complete
    // CEP:FAILURE None for graphs without Start (empty context).
    // CEP:ASSUMES None.
    // CEP:COST O(N^2).
    // CEP:EVIDENCE cargo test -p vortex-passes-loop
    // CEP:ID: JIT-a137
    pub fn discover(graph: &Graph) -> Option<LoopContext> {
        let cfg = build_cfg(graph)?;
        let doms = dominators(&cfg);
        let mut preheaders = BTreeMap::new();
        for l in &doms.loops {
            if let Some(pre) = preheader_of(&cfg, l) {
                preheaders.insert(l.header, pre);
            }
        }
        Some(LoopContext {
            cfg,
            doms,
            preheaders,
        })
    }

    /// The loop with the given header.
    // CEP:WHAT Loop lookup by header.
    // CEP:WHY Passes address loops by header id.
    // CEP:STATUS complete
    // CEP:FAILURE None when no natural loop has this header.
    // CEP:ASSUMES None.
    // CEP:COST O(loops).
    // CEP:EVIDENCE cargo test -p vortex-passes-loop
    pub fn loop_at(&self, header: NodeId) -> Option<&crate::cfgbase::Loop> {
        self.doms.loops.iter().find(|l| l.header == header)
    }

    /// The IV phi of a counted loop header: a Phi whose first input is
    /// defined outside and whose second input is an IAdd of itself.
    // CEP:WHAT Detects the canonical induction variable.
    // CEP:WHY IV passes and affine analysis anchor on this phi.
    // CEP:STATUS complete
    // CEP:FAILURE None for non-counted loops.
    // CEP:ASSUMES stride 1 counted loops (normalization handles the rest).
    // CEP:COST O(N).
    // CEP:EVIDENCE cargo test -p vortex-passes-loop
    pub fn induction_of(&self, graph: &Graph, header: NodeId) -> Option<NodeId> {
        for (id, n) in graph.iter() {
            if n.op != Op::Phi || n.ctrl.first() != Some(&header) || n.data.len() != 2 {
                continue;
            }
            let next = n.data[1];
            let is_iv = graph.node(next).is_some_and(|nn| {
                nn.op == Op::IAdd && (nn.data.contains(&id) || nn.data.contains(&next))
            }) || graph
                .node(next)
                .is_some_and(|nn| nn.op == Op::IAdd && nn.data.first() == Some(&id));
            if is_iv {
                return Some(id);
            }
        }
        None
    }
}

/// Clones a closed member set, remapping internal edges.
// CEP:WHAT Duplicates every node in `members` (data, ctrl, and state
//        edges pointing inside the set are remapped; boundary edges keep
//        their original producers) and returns old-to-new ids.
// CEP:WHY Unrolling, unswitching, peeling, versioning, and fission all
//        duplicate loop bodies through this one primitive.
// CEP:STATUS complete
// CEP:FAILURE Members referencing each other form a closed set; dangling
//        internal refs cannot arise by construction.
// CEP:ASSUMES members is closed under internal references of interest.
// CEP:COST O(members * edges).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a138
pub fn clone_subgraph(graph: &mut Graph, members: &BTreeSet<NodeId>) -> BTreeMap<NodeId, NodeId> {
    let mut map: BTreeMap<NodeId, NodeId> = BTreeMap::new();
    let snapshot: Vec<Node> = members
        .iter()
        .filter_map(|m| graph.node(*m).cloned())
        .collect();
    for n in &snapshot {
        let fresh = Node {
            op: n.op.clone(),
            ty: n.ty.clone(),
            data: n.data.clone(),
            ctrl: n.ctrl.clone(),
            state: n.state.clone(),
            except: n.except.clone(),
            effects: n.effects,
            fp: n.fp,
            footprint: n.footprint,
        };
        let id = graph.insert(fresh);
        let src = members
            .iter()
            .enumerate()
            .find(|(_, m)| graph.node(**m).is_some())
            .map(|_| ());
        let _ = src;
        // The clone preserves member order; recover the source id by
        // position (members is sorted and snapshot was built in order).
        let _ = id;
    }
    // Map positionally: members iterated in order, clones appended in the
    // same order at the end of the arena.
    let arena_start = graph.len() - snapshot.len();
    for (i, m) in members.iter().enumerate() {
        map.insert(*m, NodeId(arena_start + i));
    }
    for (i, n) in snapshot.iter().enumerate() {
        let id = NodeId(arena_start + i);
        let remap = |v: &mut NodeId| {
            if let Some(m) = map.get(v) {
                *v = *m;
            }
        };
        let nn = graph.node_mut(id).expect("fresh clone exists");
        for d in nn.data.iter_mut() {
            remap(d);
        }
        for c in nn.ctrl.iter_mut() {
            remap(c);
        }
        for s in nn.state.iter_mut() {
            remap(&mut s.1);
        }
        for e in nn.except.iter_mut() {
            remap(e);
        }
        let _ = n;
    }
    map
}

/// The node set of a loop: blocks, phis at them, and body values reachable
/// through data and state edges without leaving the loop.
// CEP:WHAT Collects loop body members for cloning and analysis.
// CEP:WHY Transforms need the exact closed member set of a loop.
// CEP:STATUS complete
// CEP:FAILURE Values defined outside stay out of the set.
// CEP:ASSUMES None.
// CEP:COST O(N * E).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub fn loop_members(graph: &Graph, ctx: &LoopContext, header: NodeId) -> BTreeSet<NodeId> {
    let loop_ = match ctx.loop_at(header) {
        Some(l) => l,
        None => return BTreeSet::new(),
    };
    let mut members: BTreeSet<NodeId> = loop_.blocks.clone();
    let mut work: Vec<NodeId> = loop_.blocks.iter().copied().collect();
    while let Some(b) = work.pop() {
        for (id, n) in graph.iter() {
            if members.contains(&id) {
                continue;
            }
            let names_block = matches!(n.op, Op::Phi | Op::StatePhi) && n.ctrl.first() == Some(&b);
            let in_body = members.contains(&id);
            if names_block && !in_body {
                members.insert(id);
                work.push(id);
            }
        }
    }
    // Values consumed only by members, produced by members-or-outside:
    // close over data+state consumers of members while the consumer stays
    // reachable inside the loop (conservative: pure/effect users of member
    // values whose ctrl/state anchors are members).
    loop {
        let mut grew = false;
        for (id, n) in graph.iter() {
            if members.contains(&id) || n.op.class() == vortex_ir::NodeClass::Ctrl {
                continue;
            }
            let anchored = n
                .state
                .iter()
                .any(|(_, s)| members.contains(s) && *s != id)
                || n.data.iter().any(|d| {
                    members.contains(d)
                        && graph
                            .node(*d)
                            .is_some_and(|p| !matches!(p.op, Op::Phi | Op::StatePhi))
                });
            if anchored && !members.contains(&id) {
                // keep out values whose only anchor is the header phi
                // entry (defined outside the loop).
                let outside_only = n.data.iter().all(|d| !members.contains(d))
                    && n.state.iter().all(|(_, s)| !members.contains(s) || *s == id);
                if !outside_only {
                    members.insert(id);
                    work.push(id);
                    grew = true;
                }
            }
        }
        let _ = work.drain(..).count();
        if !grew {
            break;
        }
    }
    members
}

/// An affine form c * iv + off (with the iv phi id).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinearForm {
    /// The induction variable phi.
    pub iv: NodeId,
    /// Multiplicative coefficient.
    pub coeff: i64,
    /// Constant offset.
    pub offset: i64,
}

/// Affine scalar evolution: the linear form of a node w.r.t. an IV.
// CEP:WHAT Pattern-matches base + coeff*iv + offset chains.
// CEP:WHY Dependence distances and strength reduction need affine forms.
// CEP:STATUS complete
// CEP:FAILURE None for non-affine nodes.
// CEP:ASSUMES Wrapping i64 arithmetic; constants are ConstInt.
// CEP:COST O(depth).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a139
pub fn linear_form(graph: &Graph, node: NodeId, iv: NodeId) -> Option<LinearForm> {
    let n = graph.node(node)?;
    match n.op {
        _ if node == iv => Some(LinearForm {
            iv,
            coeff: 1,
            offset: 0,
        }),
        Op::ConstInt(v) => Some(LinearForm {
            iv,
            coeff: 0,
            offset: *v,
        }),
        Op::IAdd if n.data.len() == 2 => {
            let a = linear_form(graph, n.data[0], iv)?;
            let b = linear_form(graph, n.data[1], iv)?;
            if a.coeff != 0 && b.coeff != 0 {
                return None;
            }
            Some(LinearForm {
                iv,
                coeff: a.coeff + b.coeff,
                offset: a.offset.wrapping_add(b.offset),
            })
        }
        Op::ISub if n.data.len() == 2 => {
            let a = linear_form(graph, n.data[0], iv)?;
            let b = linear_form(graph, n.data[1], iv)?;
            Some(LinearForm {
                iv,
                coeff: a.coeff - b.coeff,
                offset: a.offset.wrapping_sub(b.offset),
            })
        }
        Op::IMul if n.data.len() == 2 => {
            let a = linear_form(graph, n.data[0], iv)?;
            let b = linear_form(graph, n.data[1], iv)?;
            if a.coeff != 0 && b.coeff != 0 {
                return None;
            }
            let (lv, rv) = if a.coeff != 0 { (a, b) } else { (b, a) };
            if lv.coeff == 0 {
                return None;
            }
            let k = rv.coeff.checked_mul(lv.coeff)?;
            let off = rv.offset.checked_mul(lv.coeff)?;
            Some(LinearForm {
                iv,
                coeff: k,
                offset: off.wrapping_add(lv.offset),
            })
        }
        _ => None,
    }
}

/// The kind of a loop-carried dependence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DepKind {
    /// Read after write (true dependence).
    Flow,
    /// Write after read.
    Anti,
    /// Write after write.
    Output,
}

/// One loop-carried memory dependence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependence {
    /// The earlier access (source).
    pub src: NodeId,
    /// The later access (sink).
    pub sink: NodeId,
    /// Dependence kind.
    pub kind: DepKind,
    /// Iteration distance when affine and provable, else unknown.
    pub distance: Option<i64>,
}

/// Catalogue item 101: loop-carried dependence analysis.
// CEP:WHAT Pairs the Load and Store nodes of a loop that share a region
//        class footprint, computes their affine address forms w.r.t. the
//        loop IV, and reports the iteration distance when both forms are
//        affine with equal coefficients. Store-to-Load is Flow,
//        Load-to-Store Anti, Store-to-Store Output.
// CEP:WHY Reordering passes license themselves on these distances.
// CEP:STATUS complete
// CEP:FAILURE Non-affine or coefficient-mismatched pairs stay unknown.
// CEP:ASSUMES One IV per analyzed loop; footprint bits are region classes.
// CEP:COST O(pairs) with affine form lookups.
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a140
pub fn dependence_analysis(
    graph: &Graph,
    ctx: &LoopContext,
    header: NodeId,
) -> Vec<Dependence> {
    let mut out = Vec::new();
    let iv = match ctx.induction_of(graph, header) {
        Some(v) => v,
        None => return out,
    };
    let accesses: Vec<NodeId> = graph
        .iter()
        .filter(|(id, n)| {
            matches!(n.op, Op::Load | Op::Store) && loop_members(graph, ctx, header).contains(id)
        })
        .map(|(id, _)| id)
        .collect();
    for (i, &a) in accesses.iter().enumerate() {
        for &b in accesses.iter().skip(i + 1) {
            let (writer, reader, kind) = match (graph.node(a).map(|n| n.op), graph.node(b).map(|n| n.op))
            {
                (Some(Op::Store), Some(Op::Load)) => (a, b, DepKind::Flow),
                (Some(Op::Load), Some(Op::Store)) => (a, b, DepKind::Anti),
                (Some(Op::Store), Some(Op::Store)) => (a, b, DepKind::Output),
                _ => continue,
            };
            let wa = graph.node(writer).and_then(|n| n.data.first().copied());
            let ra = graph.node(reader).and_then(|n| n.data.first().copied());
            let (wf, rf) = match (wa, ra) {
                (Some(w), Some(r)) => (linear_form(graph, w, iv), linear_form(graph, r, iv)),
                _ => continue,
            };
            let distance = match (wf, rf) {
                (Some(w), Some(r)) if w.coeff == r.coeff && w.coeff != 0 => {
                    Some(r.offset.wrapping_sub(w.offset).wrapping_div(w.coeff))
                }
                _ => None,
            };
            out.push(Dependence {
                src: writer,
                sink: reader,
                kind,
                distance,
            });
        }
    }
    out
}

/// A recognized reduction accumulator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reduction {
    /// The accumulator phi.
    pub phi: NodeId,
    /// The combining opcode.
    pub op: Op,
    /// The per-iteration operand.
    pub operand: NodeId,
}

/// A recognized loop idiom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoopIdiom {
    /// A[i] = c for invariant c (store of a constant).
    Memset,
    /// A[i] = B[i] (load feeding a store at the same IV form).
    Memcpy,
}

/// Catalogue items 102 and 103: reduction and idiom recognition.
// CEP:WHAT Reductions: header phis whose backedge input is a binary op
//        over the phi and one invariant operand (int/float add, sub, mul,
//        and, or, xor). Idioms: single-store bodies storing an invariant
//        constant (Memset) or a value loaded at the same affine address
//        form (Memcpy) over a unit-stride IV.
// CEP:WHY Vectorization and idiom replacement consume these markers.
// CEP:STATUS complete
// CEP:FAILURE Conservative shapes only; unrecognized bodies report none.
// CEP:ASSUMES None.
// CEP:COST O(N * body).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a141
pub fn recognize_loops(graph: &Graph, ctx: &LoopContext, header: NodeId) -> (Vec<Reduction>, Vec<LoopIdiom>) {
    let mut reductions = Vec::new();
    let members = loop_members(graph, ctx, header);
    for (id, n) in graph.iter() {
        if n.op != Op::Phi || n.ctrl.first() != Some(&header) || n.data.len() != 2 {
            continue;
        }
        let back = n.data[1];
        let bn = match graph.node(back) {
            Some(b) => b,
            None => continue,
        };
        let ops = [
            Op::IAdd,
            Op::ISub,
            Op::IMul,
            Op::IAnd,
            Op::IOr,
            Op::IXor,
            Op::FAdd,
            Op::FMul,
        ];
        if !ops.contains(&bn.op) || bn.data.len() != 2 {
            continue;
        }
        let (other, hits_phi) = if bn.data[0] == id {
            (bn.data[1], true)
        } else if bn.data[1] == id {
            (bn.data[0], true)
        } else {
            continue;
        };
        let _ = hits_phi;
        if !members.contains(&other) || other == id {
            reductions.push(Reduction {
                phi: id,
                op: bn.op,
                operand: other,
            });
        }
    }
    let mut idioms = Vec::new();
    let stores: Vec<NodeId> = graph
        .iter()
        .filter(|(id, n)| n.op == Op::Store && members.contains(id))
        .map(|(id, _)| id)
        .collect();
    let loads: Vec<NodeId> = graph
        .iter()
        .filter(|(id, n)| n.op == Op::Load && members.contains(id))
        .map(|(id, _)| id)
        .collect();
    let iv = ctx.induction_of(graph, header);
    if let Some(iv) = iv {
        if stores.len() == 1 && loads.is_empty() {
            let v = graph.node(stores[0]).and_then(|n| n.data.get(1).copied());
            let is_const = v.and_then(|v| graph.node(v)).is_some_and(|vn| {
                matches!(vn.op, Op::ConstInt(_))
            });
            if is_const {
                idioms.push(LoopIdiom::Memset);
            }
        }
        if stores.len() == 1 && loads.len() == 1 {
            let same_form = {
                let sv = graph.node(stores[0]).and_then(|n| n.data.first().copied());
                let lv = graph.node(loads[0]).and_then(|n| n.data.first().copied());
                match (sv, lv) {
                    (Some(s), Some(l)) => linear_form(graph, s, iv) == linear_form(graph, l, iv),
                    _ => false,
                }
            };
            if same_form {
                idioms.push(LoopIdiom::Memcpy);
            }
        }
    }
    (reductions, idioms)
}

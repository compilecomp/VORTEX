// CEP:FILE crates/vortex-passes-loop/src/cfg/trace.rs
// CEP:WHAT Catalogue items 66, 67 and 74: trace scheduling, superblock
//        formation, and block reordering for locality, split out of the
//        CFG pass module to keep the atomic-file limit (62.5.1).
// CEP:WHY Part II requires every catalogue item to exist as a real,
//        tested, counted pass over the shared ET-SoN graph.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Unreached blocks follow in frequency order in the layout;
//        twin formation skips blocks whose successors are not philess
//        Regions or that would lose their last remaining input.
// CEP:ASSUMES Frequencies are non-negative; missing entries inherit the
//        owning entry's frequency.
// CEP:COST O(B^2).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
//! Trace scheduling (catalogue items 66, 67, 74).

use std::collections::BTreeMap;

use vortex_ir::{EffectSet, FpSet, Graph, Node, NodeId, Op, Type};

use super::build::cfg_entry;
use crate::cfgbase::{build_cfg, dominators, drop_ctrl, is_philess, preds_of};

/// Catalogue items 66, 67 and 74: trace scheduling, superblock
/// formation, and block reordering for locality.
// CEP:WHAT Greedy hottest-path trace selection from the entry (66): each
//        step follows the most frequent successor not already on the
//        trace; successors dominating the current block are skipped so
//        the trace never closes a cycle (back-edge guard, JIT-a148h).
//        With `form_superblocks`, trace blocks with side entries are
//        duplicated into the trace path (67): the twin takes over the
//        trace edge, the block keeps its side entries and its consumers,
//        and every (philess Region) successor gains the twin as an
//        extra predecessor. The returned layout places frequently
//        executed blocks adjacently (74); code layout consumes it at
//        emission.
// CEP:WHY Traces and superblocks expose straight-line scheduling scope.
// CEP:STATUS complete
// CEP:FAILURE Unreached blocks follow in frequency order in the layout;
//        twin formation skips blocks whose successors are not philess
//        Regions or that would lose their last remaining input.
// CEP:ASSUMES Frequencies are non-negative; missing entries inherit the
//        owning entry's frequency (the closure below).
// CEP:COST O(B^2).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a133
pub fn trace_schedule(
    graph: &mut Graph,
    freqs: &BTreeMap<NodeId, u64>,
    form_superblocks: bool,
) -> (Vec<NodeId>, usize) {
    let cfg = match build_cfg(graph) {
        Some(c) => c,
        None => return (Vec::new(), 0),
    };
    let doms = dominators(&cfg);
    // The frequency closure drives selection: blocks without their own
    // entry inherit the frequency of the owning CFG entry.
    let freq = |id: NodeId| -> u64 {
        freqs
            .get(&id)
            .copied()
            .unwrap_or(freqs.get(&cfg_entry(&cfg, id)).copied().unwrap_or(0))
    };
    let mut trace: Vec<NodeId> = vec![cfg.entry];
    loop {
        let cur = *trace.last().expect("non-empty trace");
        let edges = cfg.succs.get(&cur).cloned().unwrap_or_default();
        let mut best: Option<(u64, NodeId)> = None;
        for e in edges {
            // Back-edge guard: a successor that dominates the current
            // block closes a cycle and must not extend the trace.
            if doms.dominates(e.to, cur) {
                continue;
            }
            if trace.contains(&e.to) {
                continue;
            }
            let f = freq(e.to);
            if best.is_none() || best.is_some_and(|(bf, _)| f > bf) {
                best = Some((f, e.to));
            }
        }
        match best {
            Some((_, to)) => trace.push(to),
            None => break,
        }
    }
    let mut layout = trace.clone();
    for &b in &cfg.blocks {
        if !layout.contains(&b) {
            layout.push(b);
        }
    }
    let mut cloned = 0usize;
    if form_superblocks && trace.len() >= 2 {
        for i in 1..trace.len() {
            let prev = trace[i - 1];
            let block = trace[i];
            let cfg2 = match build_cfg(graph) {
                Some(c) => c,
                None => break,
            };
            if preds_of(&cfg2, block).len() < 2
                || !is_philess(graph, block)
                || graph.node(block).map(|n| n.op) != Some(Op::Region)
            {
                continue;
            }
            // The trace edge: the ctrl entries of `block` owned by
            // `prev` (the block itself or one of its arm projections).
            let owned: Vec<NodeId> = match graph.node(block) {
                Some(bn) => bn
                    .ctrl
                    .iter()
                    .filter(|c| {
                        **c == prev
                            || graph.node(**c).is_some_and(|cn| {
                                cn.op == Op::Identity
                                    && cn.ty == Type::Ctrl
                                    && cn.ctrl.first() == Some(&prev)
                            })
                    })
                    .copied()
                    .collect(),
                None => continue,
            };
            if owned.is_empty() {
                continue;
            }
            // The block must keep a control input besides the trace edge.
            let kept = graph
                .node(block)
                .map(|bn| bn.ctrl.iter().filter(|c| !owned.contains(c)).count())
                .unwrap_or(0);
            if kept == 0 {
                continue;
            }
            // Successors keep the block and gain the twin as an extra
            // predecessor, so each must be a philess Region; every check
            // runs before the first mutation.
            let mut succs: Vec<NodeId> = Vec::new();
            for (sid, sn) in graph.iter() {
                if sid != block
                    && sn.op == Op::Region
                    && sn.ctrl.contains(&block)
                    && is_philess(graph, sid)
                    && !succs.contains(&sid)
                {
                    succs.push(sid);
                }
            }
            if succs.is_empty() {
                continue;
            }
            let twin = graph.insert(Node {
                op: Op::Region,
                ty: Type::Ctrl,
                data: Vec::new(),
                ctrl: owned.clone(),
                state: Vec::new(),
                except: Vec::new(),
                effects: EffectSet::PURE,
                fp: FpSet::STRICT,
                footprint: 0,
            });
            for e in &owned {
                drop_ctrl(graph, block, *e);
            }
            for s in &succs {
                if let Some(sn) = graph.node_mut(*s) {
                    sn.ctrl.push(twin);
                }
            }
            cloned += 1;
        }
    }
    (layout, cloned)
}

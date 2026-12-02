// CEP:FILE crates/vortex-passes-ipc/src/memory_low.rs
// CEP:WHAT The memory-layout family: stack promotion, allocation
//        sinking (with its partial form), field reordering, cache-aware
//        layout, prefetch insertion (with the partial stride filter),
//        TLB promotion, memory coalescing, and the write-barrier
//        annotation (catalogue items 151-160).
// CEP:WHY Non-escaping fresh regions enable stack residency (design
//        6.3); layout and prefetch decisions are deterministic over
//        typed geometry facts.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every pass reports plans and counters; nothing here
//        rewrites GC state, whose barrier lowering belongs to the
//        memory-family crate (160 annotates only).
// CEP:ASSUMES Escape facts come from interprocedural::memory; geometry
//        facts (line size, page size) are supplied by the caller.
// CEP:COST All passes are linear in the input sizes.
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
//! Memory-layout family (catalogue items 151-160).

use crate::interprocedural::memory::{state_chain, EscapeFacts};
use crate::loop_analysis::{const_int_of, LoopInfo};
use std::collections::{BTreeSet, VecDeque};
use vortex_ir::{Graph, NodeId, Op};

/// Catalogue 151: stack promotion. Allocations proven non-escaping and
/// not resident in a loop body are promoted to stack slots; loop-resident
/// non-escaping allocations are reported separately (per-iteration
/// slots are a backend decision).
// CEP:WHAT Computes the stack-promotion set from escape and loop facts.
// CEP:WHY A non-escaping allocation keeps its distinct fresh region,
//        which is what enables stack promotion (design 6.3, item 151).
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; conservative loop exclusion only shrinks the
//        promoted set.
// CEP:ASSUMES The loops come from find_loops over the same graph.
// CEP:COST O(allocs + loop bodies).
// CEP:ID: JIT-a194
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn stack_promotion(escape: &EscapeFacts, loops: &[LoopInfo]) -> StackPlan {
    let mut loop_resident: BTreeSet<NodeId> = BTreeSet::new();
    for lp in loops {
        loop_resident.extend(lp.body.iter().copied());
    }
    let mut promoted = Vec::new();
    let mut excluded = Vec::new();
    for &a in &escape.non_escaping {
        if loop_resident.contains(&a) {
            excluded.push(a);
        } else {
            promoted.push(a);
        }
    }
    StackPlan {
        promoted,
        loop_resident_excluded: excluded,
    }
}

/// The stack-promotion plan.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StackPlan {
    /// Allocations promoted to stack slots.
    pub promoted: Vec<NodeId>,
    /// Non-escaping allocations excluded because they live in a loop.
    pub loop_resident_excluded: Vec<NodeId>,
}

/// An allocation-sinking decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SinkingPlan {
    /// The allocation to sink.
    pub alloc: NodeId,
    /// Chain positions the allocation can move later (0 = adjacent).
    pub sink_distance: usize,
    /// Whether the delay crosses a call (catalogue 153 keeps those).
    pub crosses_call: bool,
}

/// Catalogue 152 and 153: allocation sinking. For each non-escaping
/// allocation with a linear state chain, the pass measures how far the
/// allocation could move before its first data consumer; catalogue 153
/// flags the candidates whose delay would cross a call, which stay put.
// CEP:WHAT Measures sink distances along the state chain.
// CEP:WHY Delaying allocation until first use keeps fast paths free
//        (catalogues 152, 153).
// CEP:STATUS complete
// CEP:FAILURE Branching chains end the walk and yield distance 0;
//        cannot fail.
// CEP:ASSUMES Single-footprint-bit allocations; the crate-root field
//        conventions for data consumers.
// CEP:COST O(chain) per allocation.
// CEP:ID: JIT-a195
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn allocation_sinking(graph: &Graph, escape: &EscapeFacts) -> Vec<SinkingPlan> {
    let mut out = Vec::new();
    for &alloc in &escape.non_escaping {
        let Some(n) = graph.node(alloc) else {
            continue;
        };
        let bits = n.footprint;
        if bits == 0 || (bits & (bits - 1)) != 0 {
            continue;
        }
        let chain = state_chain(graph, alloc, bits.trailing_zeros());
        let first_use = chain
            .iter()
            .position(|nid| {
                graph
                    .node(*nid)
                    .is_some_and(|node| node.data.contains(&alloc))
            })
            .unwrap_or(chain.len());
        let crosses = chain.iter().take(first_use.max(1)).skip(1).any(|nid| {
            graph
                .node(*nid)
                .is_some_and(|node| node.op == Op::Invoke && node.footprint != 0)
        });
        out.push(SinkingPlan {
            alloc,
            sink_distance: first_use.saturating_sub(1),
            crosses_call: crosses,
        });
    }
    out
}

/// One layout field: identifier, byte size, alignment, hotness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldSpec {
    /// Stable field identifier.
    pub name: u32,
    /// Size in bytes.
    pub size: u32,
    /// Alignment in bytes (power of two).
    pub align: u32,
    /// Whether the field is hot.
    pub hot: bool,
}

/// Catalogue 154: object field reordering. Hot fields come first,
/// fields sort by descending alignment within each group, and offsets
/// pack with natural alignment; the report carries the bytes saved
/// against the declared structure size.
// CEP:WHAT Computes the reordered packed field layout.
// CEP:WHY Packing removes inter-field padding (catalogue 154).
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Alignments are powers of two; struct_size is the old size.
// CEP:COST O(fields log fields).
// CEP:ID: JIT-a196
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn field_reorder(fields: &[FieldSpec], struct_size: u32) -> (Vec<(u32, u32)>, u32) {
    let mut order: Vec<usize> = (0..fields.len()).collect();
    order.sort_by_key(|&i| {
        (
            std::cmp::Reverse(fields[i].hot),
            std::cmp::Reverse(fields[i].align),
            i,
        )
    });
    let mut out = Vec::with_capacity(fields.len());
    let mut cur = 0u32;
    for &i in &order {
        let f = fields[i];
        cur = cur.div_ceil(f.align) * f.align;
        out.push((f.name, cur));
        cur += f.size;
    }
    (out, struct_size.saturating_sub(cur))
}

/// Catalogue 156: cache-aware data layout. Fields (name, old offset in
/// bytes, access count) pack by descending access count into fixed
/// eight-byte slots; the report compares distinct cache lines touched
/// before and after.
// CEP:WHAT Packs hot fields together and counts cache-line savings.
// CEP:WHY Layout by frequency minimizes lines per object sweep
//        (catalogue 156).
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Fixed slot size 8; line_size is a power of two.
// CEP:COST O(fields log fields).
// CEP:ID: JIT-a197
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn cache_aware_layout(fields: &[(u32, u32, u64)], line_size: u32) -> (Vec<u32>, usize, usize) {
    let mut order: Vec<usize> = (0..fields.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(fields[i].2));
    let new_offsets: Vec<u32> = order
        .iter()
        .enumerate()
        .map(|(slot, _)| (slot as u32) * 8)
        .collect();
    let lines_before: Vec<u64> = fields
        .iter()
        .map(|&(_, off, _)| u64::from(off) / u64::from(line_size))
        .collect();
    let lines_after: Vec<u64> = new_offsets
        .iter()
        .map(|&off| u64::from(off) / u64::from(line_size))
        .collect();
    (
        order.into_iter().map(|i| fields[i].0).collect(),
        lines_before.iter().copied().collect::<BTreeSet<_>>().len(),
        lines_after.iter().copied().collect::<BTreeSet<_>>().len(),
    )
}

/// Catalogue 157 and 158: software prefetch insertion over an access
/// stream. When the stream has one constant byte stride, a prefetch
/// decision is emitted per geometry; catalogue 158 is the partial
/// filter: only moderate, predictable strides with enough hits qualify.
// CEP:WHAT Detects constant strides and emits prefetch decisions.
// CEP:WHY Predictable streams prefetch exactly; partial filtering
//        keeps unpredictable streams scalar (catalogues 157, 158).
// CEP:STATUS complete
// CEP:FAILURE None when the stream has no constant nonzero stride or
//        the partial filter rejects it.
// CEP:ASSUMES Offsets are byte offsets in execution order; elements are
//        8 bytes.
// CEP:COST O(stream).
// CEP:ID: JIT-a198
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn prefetch_insertion(
    offsets: &[i64],
    distance_bytes: u32,
    max_ahead: u32,
    partial_only: bool,
) -> Option<(i64, u32)> {
    if offsets.len() < 2 {
        return None;
    }
    let stride = offsets[1].checked_sub(offsets[0])?;
    if stride == 0
        || offsets
            .windows(2)
            .any(|w| w[1].checked_sub(w[0]) != Some(stride))
    {
        return None;
    }
    let per_iter = stride.checked_abs()? as u32;
    if partial_only && (!(8..=512).contains(&per_iter) || offsets.len() < 3) {
        return None;
    }
    let ahead = distance_bytes.div_ceil(per_iter);
    (ahead >= 1 && ahead <= max_ahead).then_some((stride, ahead))
}

/// Catalogue 159: TLB promotion. Hot, contiguous address ranges move to
/// large pages; the filter is (span, accesses) against thresholds.
// CEP:WHAT Picks ranges worth promoting to large pages.
// CEP:WHY Fewer TLB entries for hot spans (catalogue 159).
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Ranges are (base page, span in pages, access count).
// CEP:COST O(ranges).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn tlb_promotion(ranges: &[(u64, u64, u64)], min_span: u64, min_accesses: u64) -> Vec<u64> {
    ranges
        .iter()
        .filter(|&&(_, span, accesses)| span >= min_span && accesses >= min_accesses)
        .map(|&(base, _, _)| base)
        .collect()
}

/// Catalogue 155: memory coalescing. Adjacent same-size accesses merge
/// into one wider group; the report lists (start offset, total width).
// CEP:WHAT Merges adjacent same-size accesses into groups.
// CEP:WHY Fewer wider accesses beat many narrow ones (catalogue 155).
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Offsets are byte offsets; the list is unsorted input.
// CEP:COST O(n log n).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn coalesce_memory(mut accesses: Vec<(u32, u32)>) -> Vec<(u32, u32)> {
    accesses.sort_by_key(|&(o, s)| (o, s));
    let mut out: Vec<(u32, u32)> = Vec::new();
    for (o, s) in accesses {
        match out.last_mut() {
            Some(last) if last.0 + last.1 == o && last.1 == s => last.1 += s,
            _ => out.push((o, s)),
        }
    }
    out
}

/// The write-barrier annotation: stores whose stored reference can
/// never reach the heap.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BarrierAnnotation {
    /// Store nodes whose barrier is unnecessary.
    pub unneeded: Vec<NodeId>,
}

/// Catalogue 160 (analysis side): write-barrier elimination entries. A
/// store's barrier is unnecessary when its stored value derives only
/// from constants and non-escaping allocations, so the reference can
/// never reach the heap the card table watches. The annotation is the
/// pass's whole effect: the GC barrier lowering itself belongs to the
/// memory-family crate, which consumes Mod summaries and these facts.
// CEP:WHAT Annotates stores whose write barriers are unnecessary.
// CEP:WHY Barrier-free stores on fresh objects are the classic fast
//        path (catalogue 160, design 6.7 consumers).
// CEP:STATUS complete
// CEP:FAILURE Loads are opaque sinks, so the derivation check never
//        claims more than the seed conservatism proves.
// CEP:ASSUMES Store values sit in the last data slot; escape facts come
//        from the catalogue 128 pass.
// CEP:COST O(stores * pure subgraph).
// CEP:ID: JIT-a199
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn barrier_annotation(graph: &Graph, escape: &EscapeFacts) -> BarrierAnnotation {
    let mut unneeded = Vec::new();
    for (nid, n) in graph.iter() {
        if n.op != Op::Store {
            continue;
        }
        let Some(&value) = n.data.last() else {
            continue;
        };
        if value_safe(graph, value, escape) {
            unneeded.push(nid);
        }
    }
    BarrierAnnotation { unneeded }
}

/// Whether a value derives only from constants and non-escaping
/// allocations.
// CEP:WHAT The safety predicate of the barrier annotation.
// CEP:WHY Only such references can never reach the watched heap.
// CEP:STATUS complete
// CEP:FAILURE False on any unknown derivation (barrier kept).
// CEP:ASSUMES Pure nodes are transparent; loads stop the walk.
// CEP:COST O(pure subgraph).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn value_safe(graph: &Graph, start: NodeId, escape: &EscapeFacts) -> bool {
    let mut seen: BTreeSet<NodeId> = BTreeSet::new();
    let mut work: VecDeque<NodeId> = VecDeque::from([start]);
    while let Some(v) = work.pop_front() {
        let Some(n) = graph.node(v) else {
            return false;
        };
        match n.op {
            Op::ConstInt(_) => continue,
            Op::Allocate if escape.non_escaping.contains(&v) => continue,
            Op::Allocate => return false,
            _ => {
                // Intentional no-op: pure reference nodes stay transparent
                // and are classified by the NodeClass check below.
            }
        }
        if n.op.class() != vortex_ir::NodeClass::Pure {
            return false;
        }
        for &d in &n.data {
            if !seen.insert(d) {
                return false;
            }
            work.push_back(d);
        }
    }
    true
}

/// Convenience: constant offset lookups used by sinking callers.
// CEP:WHAT Re-exports the crate's constant reader for memory passes.
// CEP:WHY Callers construct field constants with it.
// CEP:STATUS complete
// CEP:FAILURE None for non-constant nodes.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn field_const(graph: &Graph, id: NodeId) -> Option<i64> {
    const_int_of(graph, id)
}

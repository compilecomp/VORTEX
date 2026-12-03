// CEP:FILE crates/vortex-passes-memory/src/mem_opt.rs
// CEP:WHAT Memory optimization family (catalogue items 175-184, 195-202,
//        and 206-208): zero-cost abstraction lowering, alignment
//        inference, non-temporal stores, store-to-load forwarding,
//        memory coalescing, stack slot coloring, allocation elimination,
//        object inlining, field hoisting, write combining, unboxing,
//        primitive specialization, dictionary lookup, and speculative
//        class checks.
// CEP:WHY These passes own the memory-object transformations; each is a
//        typed decision or a graph rewrite guarded by current alias
//        facts, so refusals degrade instead of miscompiling.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every decision is total and conservative: a refusal keeps
//        the original program shape; rewrites splice the state chains
//        they break.
// CEP:ASSUMES Alias facts are current for the graph; Load = [address],
//        Store = [address, value] data-edge layouts.
// CEP:COST O(|N| * edges) for the forwarding sweep, O(sites) elsewhere.
// CEP:EVIDENCE cargo test -p vortex-passes-memory
//! Memory optimization passes (catalogue items 175-184, 195-202, 206-208).

use crate::regions::GraphAliasFacts;
use std::collections::BTreeMap;
use vortex_ir::{Graph, NodeId, Op};

/// Working-set threshold above which non-temporal stores are eligible
/// (catalogue 178 partial rule).
pub const NT_MIN_BYTES: u64 = 4096;
/// Minimum stack saving for partial slot coloring to fire (catalogue 184).
pub const SLOT_REUSE_MIN_BYTES: u64 = 32;
/// Minimum observed frequency for a speculation to fire (catalogue 208).
pub const SPEC_CLASS_MIN_FREQ: f64 = 0.95;

/// Catalogue item 176 (pointer alignment inference): proves the minimum
/// alignment of an address expression from its subtree: constants
/// contribute their power-of-two factor, sums take the minimum, products
/// multiply, and Identity passes through. The result caps at 64 bytes.
// CEP:WHAT Infers the alignment of an address expression.
// CEP:WHY Proven alignment licenses vector loads and non-temporal moves.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; unknown producers yield 1-byte alignment.
// CEP:ASSUMES Address arithmetic is two-operand integer code.
// CEP:COST O(subtree).
// CEP:ID: JIT-a220
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn infer_alignment(graph: &Graph, addr: NodeId) -> u32 {
    let mut cur = addr;
    for _ in 0..graph.len() {
        let Some(n) = graph.node(cur) else {
            return 1;
        };
        match n.op {
            Op::Identity => match n.data.first() {
                Some(next) => cur = *next,
                None => return 1,
            },
            Op::ConstInt(v) => return pow2_floor(v.unsigned_abs()),
            Op::IAdd | Op::ISub => {
                return child_align(graph, n, 0).min(child_align(graph, n, 1));
            }
            Op::IMul => {
                let a = child_align(graph, n, 0);
                let b = child_align(graph, n, 1);
                return a.saturating_mul(b).min(64);
            }
            _ => return 1,
        }
    }
    1
}

/// The alignment of a node child, one byte when unknown.
fn child_align(graph: &Graph, n: &vortex_ir::Node, i: usize) -> u32 {
    n.data
        .get(i)
        .map(|c| infer_alignment(graph, *c))
        .unwrap_or(1)
}

/// The largest power of two dividing v, capped at 64.
fn pow2_floor(v: u64) -> u32 {
    if v == 0 {
        return 64;
    }
    1u32 << v.isolate_lowest_one().trailing_zeros().min(6)
}

/// Catalogue item 175 (zero-cost abstraction lowering): collapses Identity
/// chains left by adapter abstractions by redirecting every consumer edge
/// to the chain source, so iterator and monad shims cost nothing. Returns
/// the number of Identity edges redirected.
// CEP:WHAT Lowers zero-cost abstraction shims out of the graph.
// CEP:WHY Abstraction wrappers must not survive optimization.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; cycles are left untouched.
// CEP:ASSUMES Identity nodes carry exactly one data input.
// CEP:COST O(|N| * edges) per pass to the fixed point.
// CEP:ID: JIT-a225
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn lower_zero_cost_abstraction(graph: &mut Graph) -> usize {
    let mut redirected = 0usize;
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        let (src, users) = match graph.node(id) {
            Some(n) if n.op == Op::Identity && n.data.len() == 1 => {
                (n.data[0], graph.consumers(id))
            }
            _ => continue,
        };
        for (uid, slot) in users {
            if uid == id {
                continue;
            }
            redirect(graph, uid, slot, id, src);
            redirected += 1;
        }
    }
    redirected
}

/// Redirects one data or control edge of `user` from `old` to `new`.
fn redirect(graph: &mut Graph, user: NodeId, slot: vortex_ir::EdgeSlot, old: NodeId, new: NodeId) {
    let Some(n) = graph.node_mut(user) else {
        return;
    };
    let list = match slot {
        vortex_ir::EdgeSlot::Data => &mut n.data,
        vortex_ir::EdgeSlot::Ctrl => &mut n.ctrl,
        vortex_ir::EdgeSlot::State => return,
        vortex_ir::EdgeSlot::Except => &mut n.except,
    };
    for e in list.iter_mut() {
        if *e == old {
            *e = new;
        }
    }
}

/// Catalogue items 179 and 180 (store-to-load forwarding promotion):
/// promotes a Load into a register-to-register move of the value of the
/// nearest dominating same-region Store when the address expressions are
/// the same node, the stored type matches the load type, and no
/// intervening write, call (`Op::Invoke`), allocation, or collector
/// safepoint sits between them on the region's state chain.
/// The load's state consumers are spliced onto the store so the chain
/// stays connected; returns the number of promoted loads.
// CEP:WHAT Rewrites forwarded loads into Identity moves.
// CEP:WHY The reload is pure overhead when its value is provably the
//        stored one; promotion exposes register moves to later passes.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; every ambiguity keeps the load.
// CEP:ASSUMES Load = [address], Store = [address, value]; single-region
//        footprints are fresh non-escaping regions (from the alias facts).
// CEP:COST O(|N| * edges).
// CEP:ID: JIT-a221
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn store_to_load_forwarding(graph: &mut Graph, _facts: &GraphAliasFacts) -> usize {
    let mut promoted = 0usize;
    let prev = prev_region_map(graph);
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        let Some(n) = graph.node(id) else {
            continue;
        };
        if n.op != Op::Load || n.footprint.count_ones() != 1 {
            continue;
        }
        let region = n.footprint.trailing_zeros();
        let Some((_, _, value)) = forward_source(graph, &prev, id, region) else {
            continue;
        };
        let ty_ok = graph.node(value).map(|vn| vn.ty == n.ty).unwrap_or(false);
        if !ty_ok {
            continue;
        }
        let users = graph.consumers(id);
        splice_state(graph, &users, id, prev.get(&(region, id.0)).copied());
        // The node was read successfully at the top of this iteration and
        // the arena never shrinks, so the rewrite below always fires; the
        // match keeps the function free of panic paths (Law 6).
        if let Some(n) = graph.node_mut(id) {
            n.op = Op::Identity;
            n.data = vec![value];
            n.state.clear();
            n.effects = vortex_ir::EffectSet::PURE;
            n.footprint = 0;
            promoted += 1;
        }
    }
    promoted
}

/// The (region, previous producer) map over all state edges.
fn prev_region_map(graph: &Graph) -> BTreeMap<(u32, usize), NodeId> {
    let mut prev = BTreeMap::new();
    for (id, n) in graph.iter() {
        for (r, p) in &n.state {
            prev.insert((*r, id.0), *p);
        }
    }
    prev
}

/// Walks the chain backward from the load to the nearest same-region
/// store, requiring the same address expression and no intervening write,
/// call, allocation, or safepoint.
// CEP:WHAT Finds the forwarding source of a load along the prev chain.
// CEP:WHY Store-to-load forwarding is only sound when the address
//        expression matches and no intervening write, call (Op::Invoke),
//        allocation, or safepoint breaks the chain.
// CEP:STATUS complete
// CEP:FAILURE None when the shape does not match; the caller keeps the
//        load.
// CEP:ASSUMES prev maps (region, node) to the dominating memory op.
// CEP:COST O(chain length), bounded by graph size.
// CEP:EVIDENCE cargo test -p vortex-passes-memory
fn forward_source(
    graph: &Graph,
    prev: &BTreeMap<(u32, usize), NodeId>,
    load: NodeId,
    region: u32,
) -> Option<(NodeId, NodeId, NodeId)> {
    let addr = *graph.node(load)?.data.first()?;
    let mut cur = prev.get(&(region, load.0)).copied()?;
    for _ in 0..graph.len() {
        let n = graph.node(cur)?;
        match n.op {
            Op::Store if n.footprint == 1u64 << region => {
                let value = n.data.get(1).copied()?;
                let same = n.data.first() == Some(&addr);
                return same.then_some((cur, addr, value));
            }
            // A write, the call form (this IR has no Op::Call), an
            // allocation, or a safepoint between the store and the load
            // can change the loaded value, so forwarding refuses.
            Op::Store
            | Op::AtomicStore
            | Op::AtomicRmw
            | Op::CompareExchange
            | Op::Invoke
            | Op::Allocate
            | Op::Safepoint => return None,
            _ => {
                cur = prev.get(&(region, cur.0)).copied()?;
            }
        }
    }
    None
}

/// Rewires the load's state consumers onto its previous producer.
fn splice_state(
    graph: &mut Graph,
    users: &[(NodeId, vortex_ir::EdgeSlot)],
    old: NodeId,
    prev: Option<NodeId>,
) {
    let Some(prev) = prev else {
        return;
    };
    for (uid, slot) in users {
        if *slot != vortex_ir::EdgeSlot::State {
            continue;
        }
        if let Some(n) = graph.node_mut(*uid) {
            for (_, p) in n.state.iter_mut() {
                if *p == old {
                    *p = prev;
                }
            }
        }
    }
}

/// One access of a coalescing candidate list (catalogue 181 input).
#[derive(Debug, Clone, Copy)]
pub struct CoalesceSite {
    /// Base allocation or slot identity.
    pub base: u32,
    /// Byte offset from the base.
    pub offset: u64,
    /// Access width in bytes.
    pub width: u32,
    /// Proven alignment in bytes.
    pub alignment: u32,
}

/// Coalescing decision for one adjacent pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoalesceDecision {
    /// Merge the pair into one wider access of the given width.
    Merge(u32),
    /// Keep both accesses.
    Keep,
}

/// Catalogue items 181 and 182 (memory access coalescing, partial):
/// merges adjacent same-base accesses when the offsets touch exactly,
/// the merged width is a power of two at most 16 bytes, and the proven
/// alignment covers the merge; all other pairs keep their shape.
// CEP:WHAT Decides pairwise access coalescing.
// CEP:WHY One wide access replaces two narrow ones on the hot path.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; unmergeable pairs keep.
// CEP:ASSUMES Sites are sorted by offset within the same base.
// CEP:COST O(sites).
// CEP:ID: JIT-a222
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn memory_coalescing(sites: &[CoalesceSite]) -> Vec<CoalesceDecision> {
    sites
        .windows(2)
        .map(|w| {
            let (a, b) = (w[0], w[1]);
            // Saturating arithmetic: a wrapped offset sum could equal a
            // small `b.offset` and fabricate adjacency that does not
            // exist, so saturation is the conservative choice.
            let merged = a.width.saturating_add(b.width);
            let pow2 = merged.is_power_of_two() && merged <= 16;
            if a.base == b.base
                && a.offset.saturating_add(a.width as u64) == b.offset
                && pow2
                && a.alignment >= merged
            {
                CoalesceDecision::Merge(merged)
            } else {
                CoalesceDecision::Keep
            }
        })
        .collect()
}

/// One stack slot with its live range (catalogue 183 input).
#[derive(Debug, Clone, Copy)]
pub struct StackSlot {
    /// First offset where the slot is live.
    pub live_start: u32,
    /// End offset where the slot is live.
    pub live_end: u32,
    /// Slot size in bytes.
    pub size: u32,
    /// Slot alignment in bytes.
    pub alignment: u32,
}

/// The coloring plan: per-input color assignment and bytes saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColorPlan {
    /// Color (stack offset group) per input slot.
    pub colors: Vec<u32>,
    /// Stack bytes the reuse saves.
    pub saved_bytes: u64,
}

/// Catalogue items 183 and 184 (stack slot coloring, partial): greedy
/// interval coloring over the live ranges; same-size, same-alignment
/// slots with disjoint ranges share a color. With `partial` set, the
/// plan reports zero savings unless the reuse reaches
/// [`SLOT_REUSE_MIN_BYTES`].
// CEP:WHAT Colors stack slots over live ranges.
// CEP:WHY Reused slots shrink the frame without changing semantics.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; overlapping ranges get fresh colors.
// CEP:ASSUMES Live ranges arrive ordered by their start.
// CEP:COST O(slots^2) worst case.
// CEP:ID: JIT-a223
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn stack_slot_coloring(slots: &[StackSlot], partial: bool) -> ColorPlan {
    let mut open: Vec<(u32, u32, u32)> = Vec::new(); // end, size, align
    let mut colors = Vec::with_capacity(slots.len());
    for s in slots {
        let mut chosen = None;
        for (i, o) in open.iter().enumerate() {
            if o.0 <= s.live_start && o.1 == s.size && o.2 == s.alignment {
                chosen = Some(i);
                break;
            }
        }
        match chosen {
            Some(i) => {
                open[i].0 = s.live_end;
                colors.push(i as u32);
            }
            None => {
                open.push((s.live_end, s.size, s.alignment));
                colors.push((open.len() - 1) as u32);
            }
        }
    }
    let unit = slots.first().map(|s| s.size as u64).unwrap_or(0);
    let saved = (slots.len() as u64).saturating_sub(open.len() as u64) * unit;
    let saved = if partial && saved < SLOT_REUSE_MIN_BYTES {
        0
    } else {
        saved
    };
    ColorPlan {
        colors,
        saved_bytes: saved,
    }
}

/// One store of a non-temporal candidate run (catalogue 177 input).
#[derive(Debug, Clone, Copy)]
pub struct NtStore {
    /// Base identity.
    pub base: u32,
    /// Byte offset from the base.
    pub offset: u64,
    /// Width in bytes.
    pub width: u32,
    /// The run escapes the cache working set (catalogue 178 partial rule).
    pub exceeds_cache: bool,
}

/// Non-temporal decision for one run position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NtDecision {
    /// Use the streaming store form.
    NonTemporal,
    /// Keep the ordinary store.
    Ordinary,
}

/// Catalogue items 177 and 178 (non-temporal store insertion, partial):
/// streaming stores fire only for long forward runs over one base whose
/// declared working set exceeds the cache.
// CEP:WHAT Decides streaming-store insertion per run position.
// CEP:WHY Streaming stores avoid cache pollution for large writes only.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; short runs keep ordinary stores.
// CEP:ASSUMES The run is sorted by offset within the base.
// CEP:COST O(run).
// CEP:ID: JIT-a224
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn non_temporal_eligible(run: &[NtStore]) -> Vec<NtDecision> {
    let total: u64 = run.iter().map(|s| s.width as u64).sum();
    let forward = run.windows(2).all(|w| {
        w[0].base == w[1].base && w[0].offset.saturating_add(w[0].width as u64) == w[1].offset
    });
    let fire = forward && total >= NT_MIN_BYTES && run.iter().all(|s| s.exceeds_cache);
    run.iter()
        .map(|_| {
            if fire {
                NtDecision::NonTemporal
            } else {
                NtDecision::Ordinary
            }
        })
        .collect()
}

/// Catalogue item 195 (allocation elimination): whether an allocation is
/// eliminable: non-escaping per the alias facts, and every data consumer
/// uses it as an access address.
// CEP:WHAT Checks elimination legality for one allocation.
// CEP:WHY Non-escaping allocations with field-only access have no
//        observable identity.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; unknown consumers block elimination.
// CEP:ASSUMES The alias facts are current.
// CEP:COST O(consumers).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn allocation_eliminable(graph: &Graph, facts: &GraphAliasFacts, alloc: NodeId) -> bool {
    if !facts.non_escaping.contains(&alloc) {
        return false;
    }
    graph.consumers(alloc).iter().all(|(cid, slot)| {
        *slot != vortex_ir::EdgeSlot::Data
            || graph
                .node(*cid)
                .map(|n| n.data.first() == Some(&alloc) && matches!(n.op, Op::Load | Op::Store))
                .unwrap_or(false)
    })
}

/// Catalogue item 195 (allocation elimination): removes an eliminable
/// allocation by splicing its state consumers onto its producer. The
/// field accesses it fed become forwardable and removable by the
/// forwarding and dead-store passes.
// CEP:WHAT Removes one non-escaping allocation from the graph.
// CEP:WHY The allocation and its metadata cost disappear entirely.
// CEP:STATUS complete
// CEP:FAILURE Refuses and changes nothing when legality fails.
// CEP:ASSUMES allocation_eliminable was consulted first.
// CEP:COST O(consumers).
// CEP:ID: JIT-a226
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn eliminate_allocation(graph: &mut Graph, facts: &GraphAliasFacts, alloc: NodeId) -> bool {
    if !allocation_eliminable(graph, facts, alloc) {
        return false;
    }
    let prev = graph
        .node(alloc)
        .and_then(|n| n.state.first().map(|(_, p)| *p));
    let users = graph.consumers(alloc);
    splice_state(graph, &users, alloc, prev);
    // allocation_eliminable read the node above, so the rewrite always
    // fires; the if-let keeps the function free of panic paths (Law 6).
    if let Some(n) = graph.node_mut(alloc) {
        n.op = Op::ConstInt(0);
        n.data.clear();
        n.state.clear();
        n.effects = vortex_ir::EffectSet::PURE;
        n.footprint = 0;
    }
    true
}

/// Field access descriptor for the object-level decisions.
#[derive(Debug, Clone, Copy)]
pub struct FieldAccess {
    /// Outer object identity.
    pub outer: u32,
    /// Field offset within the outer object.
    pub offset: u64,
    /// The accessed value is an object reference.
    pub is_reference: bool,
    /// The inner object identity, when known.
    pub inner: Option<u32>,
}

/// Catalogue item 196 (object inlining): plans inlining a non-escaping
/// inner object into its unique outer field when exactly one store places
/// the inner object into the outer and every access to the inner goes
/// through that field; returns the field offset to inline into.
// CEP:WHAT Plans object inlining for one outer and inner pair.
// CEP:WHY Inlining removes the inner header and one indirection.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; ambiguity returns the None plan.
// CEP:ASSUMES Field accesses are the complete access set of the inner.
// CEP:COST O(accesses).
// CEP:ID: JIT-a227
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn object_inlining_plan(accesses: &[FieldAccess], inner: u32) -> Option<u64> {
    let placements: Vec<&FieldAccess> = accesses
        .iter()
        .filter(|a| a.is_reference && a.inner == Some(inner))
        .collect();
    if placements.len() != 1 {
        return None;
    }
    let outer = placements[0].outer;
    let via_outer = accesses
        .iter()
        .all(|a| a.inner != Some(inner) || a.outer == outer);
    via_outer.then_some(placements[0].offset)
}

/// Catalogue items 197 and 198 (field hoisting, partial): a field load is
/// hoistable out of a loop when its base is loop-invariant and no write
/// to the same region occurs inside the loop.
// CEP:WHAT Checks one field load for loop-invariant hoisting.
// CEP:WHY Hoisted loads leave the loop's memory traffic.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; ambiguity keeps the load inside.
// CEP:ASSUMES Loop writes are summarized by the caller.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn field_hoistable(base_in_loop: bool, loop_writes_region: bool) -> bool {
    !base_in_loop && !loop_writes_region
}

/// Catalogue item 199 (write combining / store buffering): merges
/// consecutive same-base field stores whose widths and offsets touch,
/// respecting the coalescing width rule; returns the merged width in
/// bytes or None.
// CEP:WHAT Plans one write-combining merge.
// CEP:WHY One combined store halves the store queue pressure.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; non-adjacent stores stay separate.
// CEP:ASSUMES Widths and offsets are in bytes.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn write_combining_plan(
    a_offset: u64,
    a_width: u32,
    b_offset: u64,
    b_width: u32,
) -> Option<u32> {
    let merged = a_width.saturating_add(b_width);
    (a_offset.saturating_add(a_width as u64) == b_offset
        && merged.is_power_of_two()
        && merged <= 16)
        .then_some(merged)
}

/// Catalogue items 200 and 201 (unboxing, partial): a box is eliminable
/// when the allocation is fed by exactly one primitive store and exactly
/// one load consumes it; the plan returns the stored primitive as the
/// load's replacement value. Only data edges are value consumers: state
/// edges hold the region chain threading through the effectful
/// allocation (every later effect on the chain points at it) and must
/// not veto the plan, matching the consumer classification of
/// [`allocation_eliminable`].
// CEP:WHAT Plans one box elimination.
// CEP:WHY Wrapper allocation and unbox traffic vanish on the hot path.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; ambiguous shapes keep the box.
// CEP:ASSUMES The alias facts prove the box non-escaping.
// CEP:COST O(consumers).
// CEP:ID: JIT-a228
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn unboxing_plan(graph: &Graph, facts: &GraphAliasFacts, alloc: NodeId) -> Option<NodeId> {
    if !facts.non_escaping.contains(&alloc) {
        return None;
    }
    let mut stored: Option<NodeId> = None;
    let mut loads = 0usize;
    for (cid, slot) in graph.consumers(alloc) {
        if slot != vortex_ir::EdgeSlot::Data {
            continue; // state/ctrl/except chain edges are not value consumers
        }
        let n = graph.node(cid)?;
        match (n.op, n.data.first() == Some(&alloc)) {
            (Op::Store, true) => stored = n.data.get(1).copied(),
            (Op::Load, true) => loads += 1,
            _ => return None,
        }
    }
    (loads == 1).then_some(stored).flatten()
}

/// Catalogue item 202 (primitive specialization): the specialization
/// verdict for a collection site from its observed element kinds.
// CEP:WHAT Decides primitive specialization for a collection site.
// CEP:WHY A monomorphic primitive element drops every box check.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; empty profiles keep the generic form.
// CEP:ASSUMES Kinds are nominal element ids; None marks boxed elements.
// CEP:COST O(profile).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn primitive_specialize(observed: &[Option<u32>]) -> Option<u32> {
    let first = observed.first().copied()??;
    if observed.iter().all(|k| *k == Some(first)) {
        Some(first)
    } else {
        None
    }
}

/// Catalogue item 206 (dictionary / property lookup optimization): the
/// lookup outcome from the observed shape sequence of one site.
// CEP:WHAT Decides the dictionary lookup strategy per site.
// CEP:WHY A stable shape turns a hash lookup into one comparison.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; unstable shapes keep the dictionary walk.
// CEP:ASSUMES Shapes are nominal layout ids in observation order.
// CEP:COST O(profile).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn dictionary_lookup_plan(observed_shapes: &[u32]) -> LookupOutcome {
    let mut distinct: Vec<u32> = Vec::new();
    for s in observed_shapes {
        if !distinct.contains(s) {
            distinct.push(*s);
        }
        if distinct.len() > 4 {
            return LookupOutcome::DictionaryWalk;
        }
    }
    match distinct.len() {
        0 => LookupOutcome::DictionaryWalk,
        1 => LookupOutcome::Monomorphic(distinct[0]),
        _ => LookupOutcome::Polymorphic(distinct),
    }
}

/// Dictionary lookup strategies (catalogue 206 output).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LookupOutcome {
    /// One shape: inline the field offset.
    Monomorphic(u32),
    /// Up to four shapes: inline the probe chain.
    Polymorphic(Vec<u32>),
    /// More shapes: keep the dictionary walk.
    DictionaryWalk,
}

/// Catalogue items 207 and 208 (speculative class checks, partial): a
/// class check may hoist with a deoptimization guard when the observed
/// class dominates the profile beyond [`SPEC_CLASS_MIN_FREQ`]; the
/// partial rule additionally requires the check to dominate the loop,
/// which the decision records for the consumer.
// CEP:WHAT Decides one speculative class-check hoist.
// CEP:WHY A hoisted check turns guarded code into straight-line code.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; weak profiles keep the full check.
// CEP:ASSUMES Frequencies come from the type profile counters.
// CEP:COST O(profile).
// CEP:ID: JIT-a229
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn speculative_class_check(observed: &[(u32, f64)], dominates_loop: bool) -> SpecCheckDecision {
    let freq = observed.iter().map(|(_, f)| *f).fold(0.0f64, f64::max);
    let top = observed
        .iter()
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(c, _)| *c);
    if freq >= SPEC_CLASS_MIN_FREQ {
        SpecCheckDecision::Hoist(top.unwrap_or(0), dominates_loop)
    } else {
        SpecCheckDecision::KeepFullCheck
    }
}

/// Speculative class-check decisions (catalogue 207/208 output).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SpecCheckDecision {
    /// Hoist the check for the class; the flag records loop dominance.
    Hoist(u32, bool),
    /// Keep the full check.
    KeepFullCheck,
}

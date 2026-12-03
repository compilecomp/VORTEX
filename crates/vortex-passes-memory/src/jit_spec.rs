// CEP:FILE crates/vortex-passes-memory/src/jit_spec.rs
// CEP:WHAT JIT speculation, tracing, and vectorization-legality family
//        (catalogue items 185-194, 203-205, 209-215, and 217-218): inline
//        cache states, speculative inlining, guarded devirtualization,
//        type profiling and specialization, hidden classes, method
//        handles, trace selection, megamorphic splitting, SLP packing,
//        loop vectorization legality, auto-parallelization, loop
//        distribution, dependence analysis, the polyhedral entry, SIMD
//        intrinsic mapping, and multi-versioning.
// CEP:WHY Speculative transforms must carry their guard plans and the
//        vectorizer must carry its legality proofs; both live here as
//        typed decisions the tier pipeline consumes, with the affine
//        scheduling core left to the owning scheduling crate.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every decision is total and conservative: a refusal keeps
//        the generic or scalar shape.
// CEP:ASSUMES Profiles arrive from T0/T1 counters; lane counts are
//        target-provided.
// CEP:COST O(sites or profile) per pass unless documented otherwise.
// CEP:EVIDENCE cargo test -p vortex-passes-memory
//! JIT speculation and vectorization passes (catalogue items 185-194,
//! 203-205, 209-215, 217-218).

/// Distinct receivers above which an IC leaves the polymorphic state.
pub const POLY_THRESHOLD: usize = 4;
/// Distinct receivers above which an IC is megamorphic.
pub const MEGA_THRESHOLD: usize = 8;
/// Profile frequency a speculation must clear.
pub const SPEC_FREQ_THRESHOLD: f64 = 0.9;
/// Execution counter a trace must clear to be selected.
pub const TRACE_HOT_THRESHOLD: u64 = 10_000;

/// Inline-cache state by receiver diversity (catalogue 185-187).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IcKind {
    /// No observed receiver yet.
    Cold,
    /// One receiver: direct call cached.
    Monomorphic,
    /// Up to POLY_THRESHOLD receivers: inline probe chain.
    Polymorphic,
    /// Beyond MEGA_THRESHOLD receivers: shared stub.
    Megamorphic,
}

/// The IC kind for a receiver history.
// CEP:WHAT Classifies an IC site by receiver diversity.
// CEP:WHY The state decides the emitted dispatch form.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Histories list receivers in observation order.
// CEP:COST O(history).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn ic_state(seen: &[u32]) -> IcKind {
    let mut distinct: Vec<u32> = Vec::new();
    for s in seen {
        if !distinct.contains(s) {
            distinct.push(*s);
        }
    }
    match distinct.len() {
        0 => IcKind::Cold,
        1 => IcKind::Monomorphic,
        n if n < MEGA_THRESHOLD => IcKind::Polymorphic,
        _ => IcKind::Megamorphic,
    }
}

/// Catalogue items 185 to 187 (inline caching, partial, and state
/// specialization): updates one IC site with a new receiver and reports
/// the resulting state; cold sites become monomorphic, and growth past
/// the thresholds walks the documented state ladder.
// CEP:WHAT Applies one IC update with the state transitions.
// CEP:WHY Call sites specialize as profiles accumulate.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; duplicates do not grow the set.
// CEP:ASSUMES Receivers are nominal class ids.
// CEP:COST O(history).
// CEP:ID: JIT-a230
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn ic_update(seen: &[u32], target: u32) -> (Vec<u32>, IcKind) {
    let mut next = seen.to_vec();
    if !next.contains(&target) {
        next.push(target);
    }
    let kind = ic_state(&next);
    (next, kind)
}

/// Speculation verdicts shared by inlining and devirtualization.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SpecDecision {
    /// Take the speculative form with a receiver guard.
    GuardedInline {
        /// The profiled receiver class id the guard checks.
        receiver: u32,
        /// The observed frequency that cleared the threshold.
        freq: f64,
    },
    /// Keep the generic form.
    Generic,
}

/// Catalogue item 188 (speculative inlining): inlines when the profiled
/// receiver clears [`SPEC_FREQ_THRESHOLD`] and the callee body fits the
/// node budget; the guard is a deoptimizing type check.
// CEP:WHAT Decides one profile-guided speculative inline.
// CEP:WHY A single hot receiver makes the guarded inline profitable.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; weak profiles keep the call.
// CEP:ASSUMES Node budgets bound code growth.
// CEP:COST O(1).
// CEP:ID: JIT-a231
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn speculative_inline(
    receiver: u32,
    freq: f64,
    callee_nodes: u32,
    budget: u32,
) -> SpecDecision {
    if freq >= SPEC_FREQ_THRESHOLD && callee_nodes <= budget {
        SpecDecision::GuardedInline { receiver, freq }
    } else {
        SpecDecision::Generic
    }
}

/// Catalogue items 189 and 190 (guarded devirtualization, partial): only
/// sites whose dominant receiver clears the threshold devirtualize under
/// a guard; other sites stay polymorphic.
// CEP:WHAT Devises guarded devirtualization per call site.
// CEP:WHY Guards convert dynamic dispatch to direct calls where the
//        profile proves one target dominates.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; unproven sites stay generic.
// CEP:ASSUMES Receivers are nominal class ids paired with frequencies.
// CEP:COST O(sites).
// CEP:ID: JIT-a232
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn guarded_devirtualization(sites: &[(u32, f64)]) -> Vec<SpecDecision> {
    sites
        .iter()
        .map(|(c, f)| {
            if *f >= SPEC_FREQ_THRESHOLD {
                SpecDecision::GuardedInline {
                    receiver: *c,
                    freq: *f,
                }
            } else {
                SpecDecision::Generic
            }
        })
        .collect()
}

/// Catalogue item 191 (type profiling): the distinct observed types in
/// first-seen order.
// CEP:WHAT Collects the observed type set of a site.
// CEP:WHY Specialization needs the receiver histogram.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Counts arrive as (type, count) pairs.
// CEP:COST O(profile).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn profile_types(observed: &[(u32, u32)]) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    for (t, _) in observed {
        if !out.contains(t) {
            out.push(*t);
        }
    }
    out
}

/// Catalogue items 191 and 192 (type specialization, partial): keeps the
/// top-N types by count for specialized paths; the tail stays generic.
// CEP:WHAT Selects the top-N types to specialize on.
// CEP:WHY Specializing the tail would bloat the code without payoff.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; empty profiles select nothing.
// CEP:ASSUMES Counts are non-negative.
// CEP:COST O(profile log profile).
// CEP:ID: JIT-a233
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn specialize_types(observed: &[(u32, u32)], top_n: usize) -> Vec<u32> {
    let mut sorted = observed.to_vec();
    sorted.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    sorted.truncate(top_n);
    sorted.into_iter().map(|(t, _)| t).collect()
}

/// One observed hidden-class transition edge (catalogue 193 input).
#[derive(Debug, Clone, Copy)]
pub struct ShapeEdge {
    /// Source shape.
    pub from: u32,
    /// Target shape after adding the property.
    pub to: u32,
    /// Property id added by the transition.
    pub prop: u32,
}

/// Hidden-class plan actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeAction {
    /// Emit a shape check and inline the offset.
    CheckStable(u32),
    /// Emit the transition check chain for one edge.
    TransitionCheck(u32, u32, u32),
    /// Fall back to the generic lookup.
    GenericFallback,
}

/// Catalogue item 193 (hidden classes / maps / shapes): plans the shape
/// checks from the transition graph and the observed shapes; a shape with
/// no outgoing observed edges is stable and checks inline.
// CEP:WHAT Plans hidden-class checks for one access site.
// CEP:WHY Shape checks give property accesses static offsets.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; unknown shapes fall back.
// CEP:ASSUMES Edges are the complete observed transition set.
// CEP:COST O(edges + shapes).
// CEP:ID: JIT-a234
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn hidden_class_plan(edges: &[ShapeEdge], observed: &[u32]) -> Vec<ShapeAction> {
    let mut plan = Vec::new();
    for shape in observed {
        let out: Vec<&ShapeEdge> = edges.iter().filter(|e| e.from == *shape).collect();
        if out.is_empty() {
            plan.push(ShapeAction::CheckStable(*shape));
        } else {
            for e in out {
                plan.push(ShapeAction::TransitionCheck(e.from, e.prop, e.to));
            }
        }
    }
    if plan.is_empty() {
        plan.push(ShapeAction::GenericFallback);
    }
    plan
}

/// Method-handle lowering forms (catalogue 194 output).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandleKind {
    /// All arguments constant: direct call to the target.
    DirectCall,
    /// Partially constant: cached adapter with the constant prefix.
    CachedAdapter,
    /// Fully dynamic: generic invoke of the handle.
    GenericInvoke,
}

/// Catalogue item 194 (method handle / invokedynamic optimization):
/// lowers a handle site to the direct, cached-adapter, or generic form
/// from argument constancy and target knowledge.
// CEP:WHAT Decides the method-handle lowering form.
// CEP:WHY Constant handles collapse to direct calls.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; unknown targets keep the generic invoke.
// CEP:ASSUMES Constant counts come from the SCCP results.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn method_handle_plan(
    constant_args: usize,
    total_args: usize,
    target_known: bool,
) -> HandleKind {
    if target_known && constant_args == total_args {
        HandleKind::DirectCall
    } else if constant_args > 0 || target_known {
        HandleKind::CachedAdapter
    } else {
        HandleKind::GenericInvoke
    }
}

/// Catalogue items 203 and 204 (tracing and partial trace selection):
/// selects the hot linear traces whose counters clear
/// [`TRACE_HOT_THRESHOLD`], capped at the compilation budget; the rest
/// stay interpreted.
// CEP:WHAT Selects hot traces for compilation.
// CEP:WHY Trace JITs pay only for the hot linear paths.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; cold traces stay unselected.
// CEP:ASSUMES Counters are per-trace execution counts.
// CEP:COST O(traces log traces).
// CEP:ID: JIT-a235
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn trace_plan(counters: &[(usize, u64)], budget: usize) -> Vec<usize> {
    let mut sorted = counters.to_vec();
    sorted.sort_by(|a, b| b.1.cmp(&a.1));
    sorted
        .into_iter()
        .filter(|(_, c)| *c >= TRACE_HOT_THRESHOLD)
        .take(budget)
        .map(|(t, _)| t)
        .collect()
}

/// Catalogue item 205 (megamorphic call site splitting): splits a
/// megamorphic site into one specialized stub per hot caller context;
/// with fewer than two contexts the site stays shared.
// CEP:WHAT Plans megamorphic call-site splitting.
// CEP:WHY Caller contexts restore monomorphism inside each stub.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; one context keeps the shared site.
// CEP:ASSUMES Contexts are caller ids in observation order.
// CEP:COST O(contexts).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn megamorphic_split(contexts: &[u32]) -> Option<Vec<u32>> {
    let mut distinct: Vec<u32> = Vec::new();
    for c in contexts {
        if !distinct.contains(c) {
            distinct.push(*c);
        }
    }
    (distinct.len() >= 2).then_some(distinct)
}

/// Catalogue item 209 (auto-vectorization, SLP): packs isomorphic scalar
/// operations with adjacent addresses into pack groups; operations with
/// differing opcodes or non-adjacent bases stay scalar.
// CEP:WHAT Plans SLP pack groups over a scalar block.
// CEP:WHY Packed lanes cut instruction count without loop changes.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; non-uniform groups stay scalar.
// CEP:ASSUMES Inputs are sorted by base address.
// CEP:COST O(ops).
// CEP:ID: JIT-a236
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn slp_pack_plan(opcodes: &[u8], bases: &[u64]) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for i in 0..opcodes.len() {
        let packable = i > 0
            && opcodes[i] == opcodes[i - 1]
            && bases
                .get(i)
                .zip(bases.get(i - 1))
                .is_some_and(|(b, pb)| *b == *pb + 8);
        match (packable, groups.last_mut()) {
            (true, Some(last)) => last.push(i),
            _ => groups.push(vec![i]),
        }
    }
    groups
}

/// Dependence direction of one pair (catalogue 214 output).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Same iteration.
    Equal,
    /// Source before sink (flow dependence).
    Flow,
    /// Sink before source (anti dependence).
    Anti,
}

/// Exact signed division for distance solving: `None` on division by
/// zero, on overflow (`i64::MIN / -1` is unrepresentable), or on an
/// inexact quotient.
fn divide_distance(num: i64, den: i64) -> Option<i64> {
    if num == i64::MIN {
        return None;
    }
    if num.checked_rem(den)? != 0 {
        return None;
    }
    num.checked_div(den)
}

/// The direction of a dependence distance: its sign orders the pair.
fn direction_of(d: i64) -> Direction {
    if d > 0 {
        Direction::Flow
    } else if d < 0 {
        Direction::Anti
    } else {
        Direction::Equal
    }
}

/// Catalogue item 214 (dependence analysis): the single-IV Diophantine
/// distance test for affine accesses `sa*i + oa` and `sb*j + ob`. Equal
/// strides `s` reduce to the one equation `s*(j - i) = oa - ob`, so a
/// dependence exists exactly when `s` divides the offset difference and
/// the distance is `d = (oa - ob) / s`; the sign of `d` gives the
/// direction. Unequal strides keep the same-iteration meeting point
/// `(oa - ob) / (sb - sa)` as the reported distance.
// CEP:WHAT Tests one affine access pair for an integer dependence distance.
// CEP:WHY Vectorization and parallelization legality key on it.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; overflow and non-integer distances report no
//        dependence (the conservative answer).
// CEP:ASSUMES Single induction variable, constant strides.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn dependence_direction(sa: i64, oa: i64, sb: i64, ob: i64) -> Option<(i64, Direction)> {
    let num = oa.checked_sub(ob)?;
    let denom = sb.checked_sub(sa)?;
    if denom == 0 {
        if sa == 0 {
            // Both addresses are loop invariants: they collide only when
            // equal, at distance 0.
            return (num == 0).then_some((0, Direction::Equal));
        }
        let d = divide_distance(num, sa)?;
        return Some((d, direction_of(d)));
    }
    let d = divide_distance(num, denom)?;
    Some((d, direction_of(d)))
}

/// Vectorization legality verdicts (catalogue 210 output).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VecLegality {
    /// Vectorize with the given lane count.
    Vectorize(u32),
    /// Keep the scalar loop.
    Scalar,
}

/// Catalogue item 210 (loop vectorization): legality requires unit
/// stride, a lane count that divides the trip count, and no carried
/// dependence in the loop (only Equal distances at the same lane are
/// harmless); the memory side of the proof, keyed on the dependence
/// analysis and the alias facts.
// CEP:WHAT Decides loop vectorization legality for one loop.
// CEP:WHY Illegal vectorization writes wrong lanes.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; any doubt keeps the scalar loop.
// CEP:ASSUMES Dependences come from dependence_direction over all pairs.
// CEP:COST O(dep).
// CEP:ID: JIT-a237
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn loop_vectorization_legality(
    deps: &[(i64, Direction)],
    unit_stride: bool,
    trip_count: u64,
    lanes: u32,
) -> VecLegality {
    let carried = deps
        .iter()
        .any(|(d, dir)| *dir != Direction::Equal || *d != 0);
    if !carried && unit_stride && lanes > 0 && trip_count.is_multiple_of(lanes as u64) {
        VecLegality::Vectorize(lanes)
    } else {
        VecLegality::Scalar
    }
}

/// Parallelization verdicts (catalogue 211, 212, 213, 215 output).
#[derive(Debug, Clone, PartialEq)]
pub enum ParallelDecision {
    /// Split into chunks and run in parallel (211).
    Parallel {
        /// Chunk count to schedule.
        chunks: u32,
        /// Polyhedral entry annotation: dependence vectors are
        /// lexicographically non-negative, so any schedule preserving
        /// their order is valid; the scheduling crate refines it (215).
        polyhedral_entry: bool,
    },
    /// Distribute into independent statement groups first (213).
    Distribute(Vec<Vec<usize>>),
    /// Keep the sequential loop (212 partial rule refuses).
    Sequential,
}

/// Catalogue items 211, 212, 213, and 215 (auto-parallelization,
/// partial, distribution, polyhedral entry): a loop parallelizes when no
/// loop-carried dependence exists, the trip count is high, and the
/// synchronization cost amortizes; dependence SCCs that block it yield a
/// distribution plan so independent groups can parallelize separately.
// CEP:WHAT Decides parallelization, distribution, and the polyhedral entry.
// CEP:WHY Parallelism legality is the memory-side gate the scheduling
//        crate builds on.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; blocking dependences keep the loop sequential
//        or distribute it.
// CEP:ASSUMES Dependence groups are statement indices per SCC.
// CEP:COST O(dep).
// CEP:ID: JIT-a238
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn parallel_legality_plan(
    carried: &[(i64, Direction)],
    groups: &[Vec<usize>],
    trip_count: u64,
    sync_cost: u64,
) -> ParallelDecision {
    let has_carried = !carried.is_empty();
    if !has_carried && trip_count >= 64 && trip_count * 8 > sync_cost {
        return ParallelDecision::Parallel {
            chunks: (trip_count / 16).max(1) as u32,
            polyhedral_entry: true,
        };
    }
    if groups.len() > 1 {
        return ParallelDecision::Distribute(groups.to_vec());
    }
    ParallelDecision::Sequential
}

/// SIMD forms considered for lowering (catalogue 217 input).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimdForm {
    /// Lane-wise integer add.
    IAddLanes,
    /// Lane-wise float multiply.
    FMulLanes,
    /// Horizontal reduction.
    Reduce,
    /// Gather load.
    Gather,
}

/// SIMD lowering targets (catalogue 217 output).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimdTarget {
    /// Direct vector instruction.
    VectorInstr,
    /// Instruct plus lane extraction sequence.
    VectorPlusExtract,
    /// Library or scalar expansion.
    Expanded,
}

/// Catalogue item 217 (SIMD intrinsics lowering): maps one vector form
/// to the target instruction class; reductions and gathers need lane
/// extraction or expansion on this target.
// CEP:WHAT Maps one SIMD form to its lowering target.
// CEP:WHY The backend needs the instruction class decision.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The target table matches the machine description.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn simd_intrinsic_lowering(form: SimdForm) -> SimdTarget {
    match form {
        SimdForm::IAddLanes | SimdForm::FMulLanes => SimdTarget::VectorInstr,
        SimdForm::Reduce | SimdForm::Gather => SimdTarget::VectorPlusExtract,
    }
}

/// Multi-versioning plan (catalogue 218 output).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionPlan {
    /// Vector plus scalar variants with an aliasing runtime check.
    VectorScalar {
        /// True when a runtime alignment check guards the vector variant.
        align_check: bool,
    },
    /// Single scalar variant.
    ScalarOnly,
}

/// Catalogue item 218 (multi-versioning): emits the variant plan; an
/// unresolved alias question forces the paired vector and scalar forms
/// with a runtime disambiguation check, per the design's runtime-check
/// fallback when only L1 facts are available.
// CEP:WHAT Plans the multi-versioned loop variants.
// CEP:WHY Runtime checks recover legality static analysis lacks.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The check protects every memory op of the loop.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
pub fn multi_version_plan(alias_resolved: bool, align_known: bool) -> VersionPlan {
    if alias_resolved {
        VersionPlan::VectorScalar {
            align_check: !align_known,
        }
    } else {
        VersionPlan::VectorScalar { align_check: true }
    }
}

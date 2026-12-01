// CEP:FILE crates/vortex-camt/src/gsc.rs
// CEP:WHAT Gather/Scatter Coalescing (design 6.3): bounds-proof-driven
//        widening legality, the recipe matrix, scatter-ordering legality,
//        the GC barrier law, and the priced fault-suppress variants.
// CEP:WHY Design 6.3: coalescing is emitted only over a conjunction of
//        bounds proofs, region classes, strides, and alignment proofs;
//        unprovable widening is not emitted.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every refusal returns GscRecipe::Unchanged with a reason;
//        the original access pattern is never replaced by a guess.
// CEP:ASSUMES Shapes come from shape::extract_shape; proofs come from the
//        catalogue-100 machinery; alias facts are current.
// CEP:COST O(1) per shape after table lookup; recipe emission O(k).
// CEP:EVIDENCE cargo test -p vortex-camt
//! Gather/Scatter Coalescing legality and recipes (design 6.3).

use crate::hierarchy::MemoryHierarchy;
use crate::shape::{extract_shape, AliasFacts, MaskClass, RejectReason, Shape, VectorMemOp};

/// A lane bounds proof over the widened range (catalogue optimization 100
/// machinery). Bytes are relative to the lane-0 address; `high_byte` is
/// exclusive. The proof covers all lanes under the mask.
#[derive(Debug, Clone, Copy)]
pub struct BoundsProof {
    /// Lowest proven byte offset relative to lane 0.
    pub low_byte: i64,
    /// Exclusive upper bound of the proven byte window.
    pub high_byte: i64,
}

/// Target fault-suppress feature fact (design 6.3 optional variants).
#[derive(Debug, Clone, Copy)]
pub struct FaultSuppress {
    /// Whether the target's gather/scatter or wide forms suppress faults
    /// (AVX-512-class).
    pub supported: bool,
}

/// Recovery spill slots for fault-suppress variants: the original address,
/// index, and mask operands (design 6.3 prices them).
pub const RECOVERY_SPILL_SLOTS: u32 = 3;

/// What the widened recipe would touch and how lanes map into it.
#[derive(Debug, Clone, Copy)]
pub struct WideningRequest {
    /// Element size in bytes.
    pub elem_size: u32,
    /// Per-lane step in bytes; zero for broadcast.
    pub stride_bytes: u64,
    /// Total bytes the widened recipe touches (the widened range).
    pub full_span_bytes: u64,
    /// Vector length in lanes.
    pub lanes: u32,
    /// Mask class.
    pub mask: MaskClass,
    /// Proven alignment in bytes.
    pub alignment: u32,
    /// Whether elements are references (GC barrier law).
    pub is_reference: bool,
}

/// Result of widening legality (design 6.3, invariants 1 and 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WideningDecision {
    /// Legal widening over the proven prefix; tail lanes blend scalar.
    Legal {
        /// Lanes covered by the widened access.
        covered_lanes: u32,
        /// Lanes left to the scalar blend.
        blend_tail_lanes: u32,
    },
    /// Legal only as the fault-suppress variant with mask test and
    /// original-order recovery.
    FaultSuppressLegal {
        /// Spilled operands priced by the cost model.
        recovery_spill_slots: u32,
    },
    /// Widening refused for a documented reason.
    Refused(WideningRefusal),
}

/// Why widening was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WideningRefusal {
    /// Reference elements: per-lane load barriers would be elided (6.3).
    ReferenceElements,
    /// Alignment a is unknown or below the element size e.
    Unaligned,
    /// No lane bounds proof, or the proof does not start at the base.
    NoBoundsProof,
    /// Interior mask whose padded lanes the proof does not cover, on a
    /// target without fault-suppress forms.
    PartialInteriorProof,
    /// The proof covers no lane at all.
    ZeroCoverage,
}

/// Scatter-ordering legality for wide stores (design 6.3, invariant 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderingLegality {
    /// All reordered targets lie in region classes unrelated by MayAlias.
    Provable,
    /// Legal only across the vectorization skeleton's versioning check.
    VersionedGuard,
    /// No legality route; the scatter stays uncoalesced.
    Unsafe,
}

/// Why a coalescing decision left the op unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GscRejectReason {
    /// The shape was rejected by the design 6.2 rule.
    ShapeRejected(RejectReason),
    /// FFI-exposed, capability-pinned, or raw-pointer memory.
    PinnedMemory,
    /// Reference elements under the GC barrier law (design 6.3).
    ReferenceElements,
    /// No lane bounds proof over the widened range.
    NoBoundsProof,
    /// Interior mask not covered by the proof without fault suppression.
    PartialInteriorProof,
    /// Alignment unknown or below the element size.
    Unaligned,
    /// The proof covers no lane.
    ZeroCoverage,
    /// The stride is outside the recipe matrix (design 6.3).
    StrideOutsideMatrix,
    /// A store stride above the element size would write inter-element
    /// holes; the recipe matrix defines no such store form.
    StoreStrideNotCoalescable,
    /// Reordering the element writes has no legality route.
    ReorderingUnsafe,
    /// A needed Memory Hierarchy table entry is missing (design 6.2).
    MissingHierarchyEntry,
    /// The compare-and-select recipe is unmodeled on this target.
    CompareSelectUnmodeled,
    /// The GSC pass is disabled by the run configuration
    /// ([`crate::CamtConfig`]); the op is left untouched.
    PassDisabled,
}

/// The coalescing recipe selected for one vector memory op.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GscRecipe {
    /// The op stays as it is; the reason documents why.
    Unchanged(GscRejectReason),
    /// Wide contiguous load over the proven prefix, scalar tail blend.
    WideLoad {
        /// Lanes covered by the wide access.
        covered_lanes: u32,
        /// Lanes left to the blend.
        blend_tail_lanes: u32,
    },
    /// Wide contiguous store.
    WideStore {
        /// Lanes written by the wide store.
        lanes: u32,
        /// True when legality rests on a versioning guard.
        versioning_guard: bool,
    },
    /// Deinterleave: k wide loads plus lane-select shuffles (loads only).
    Deinterleave {
        /// The deinterleave factor k.
        factor: u32,
        /// Lanes covered by the wide loads.
        covered_lanes: u32,
        /// Lanes left to the blend.
        blend_tail_lanes: u32,
    },
    /// Broadcast load for a zero-stride splat.
    BroadcastLoad,
    /// The gather is retained (primitive indexed shapes without a better
    /// modeled recipe).
    GatherRetained,
    /// The scatter is retained.
    ScatterRetained,
    /// Vectorized compare-and-select where the TMD models it favorable.
    CompareSelect,
    /// Fault-suppress wide access with post-instruction mask test and
    /// original-order element-by-element recovery.
    FaultSuppressWide {
        /// Lanes of the wide access.
        lanes: u32,
        /// Whether the wide access is a store.
        is_store: bool,
        /// The post-instruction mask/fault-flag test is present.
        mask_test: bool,
        /// Spilled original operands for the recovery path.
        recovery_spill_slots: u32,
    },
}

/// Widening legality over a lane bounds proof (design 6.3, invariants 1
/// and 2): the widened byte range must be proven in-bounds for all lanes
/// under the mask, trailing masks widen the proved prefix and blend the
/// tail, interior masks widen only over the full padded range or through
/// the priced fault-suppress variant.
// CEP:WHAT Implements bounds-proof-driven widening legality.
// CEP:WHY Design red-team note 3: the bounds-proof default replaces
//        fault-driven recovery and removes the benign-fault cliff.
// CEP:STATUS complete
// CEP:FAILURE Refuses with WideningRefusal; never emits an unproven range.
// CEP:ASSUMES proof covers all lanes under the mask relative to lane 0.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a06
#[must_use]
pub fn widening_legality(
    req: &WideningRequest,
    proof: Option<&BoundsProof>,
    fs: &FaultSuppress,
) -> WideningDecision {
    if req.is_reference {
        return WideningDecision::Refused(WideningRefusal::ReferenceElements);
    }
    if req.alignment == 0 || req.alignment < req.elem_size {
        return WideningDecision::Refused(WideningRefusal::Unaligned);
    }
    let Some(p) = proof else {
        return WideningDecision::Refused(WideningRefusal::NoBoundsProof);
    };
    if p.low_byte > 0 {
        return WideningDecision::Refused(WideningRefusal::NoBoundsProof);
    }
    let e = u64::from(req.elem_size);
    if req.stride_bytes == 0 {
        // Broadcast: every lane reads one mask-independent address.
        if p.high_byte >= e as i64 {
            return WideningDecision::Legal {
                covered_lanes: req.lanes,
                blend_tail_lanes: 0,
            };
        }
        return WideningDecision::Refused(WideningRefusal::ZeroCoverage);
    }
    let covered = if p.high_byte < e as i64 {
        0
    } else {
        let span = (p.high_byte as u64 - e) / req.stride_bytes + 1;
        span.min(u64::from(req.lanes)) as u32
    };
    match req.mask {
        MaskClass::Trailing => {
            if covered == 0 {
                WideningDecision::Refused(WideningRefusal::ZeroCoverage)
            } else {
                WideningDecision::Legal {
                    covered_lanes: covered,
                    blend_tail_lanes: req.lanes - covered,
                }
            }
        }
        MaskClass::Interior => {
            if p.high_byte as u64 >= req.full_span_bytes {
                WideningDecision::Legal {
                    covered_lanes: req.lanes,
                    blend_tail_lanes: 0,
                }
            } else if fs.supported {
                WideningDecision::FaultSuppressLegal {
                    recovery_spill_slots: RECOVERY_SPILL_SLOTS,
                }
            } else {
                WideningDecision::Refused(WideningRefusal::PartialInteriorProof)
            }
        }
    }
}

/// Scatter-ordering legality for a coalesced wide store (design 6.3,
/// invariant 3): all target elements must lie in one region class unrelated
/// by MayAlias to everything reordered across, or cross a versioning check.
// CEP:WHAT Classifies scatter reordering legality from alias facts.
// CEP:WHY Wide stores reorder element writes; foreign observers could see
//        a different order without the alias or versioning route.
// CEP:STATUS complete
// CEP:FAILURE Returns Unsafe; the caller keeps the uncoalesced scatter.
// CEP:ASSUMES reordered_across_footprint carries the region-class bitmask
//        of the other memory ops the reorder crosses.
// CEP:COST O(bits) with O(pairs) per set bit.
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a07
#[must_use]
pub fn scatter_ordering_legality(
    region: u32,
    reordered_across_footprint: u64,
    alias: &AliasFacts,
) -> OrderingLegality {
    let mut conflicts = false;
    let mut bit = reordered_across_footprint;
    let mut class = 0u32;
    while bit != 0 {
        if bit & 1 != 0 && alias.may_alias(region, class) {
            conflicts = true;
        }
        bit >>= 1;
        class += 1;
    }
    if !conflicts {
        OrderingLegality::Provable
    } else if alias.versioning_available {
        OrderingLegality::VersionedGuard
    } else {
        OrderingLegality::Unsafe
    }
}

/// Coalescing decision for one vector memory op (design 6.3): shape
/// extraction, pinned-memory rejection, the GC barrier law, the recipe
/// matrix, and cost selection over the Memory Hierarchy tables.
// CEP:WHAT Selects the coalescing recipe for one vector memory op.
// CEP:WHY Design 6.3: legality first, then cost selection by the tables;
//        any missing fact keeps the original access pattern.
// CEP:STATUS complete
// CEP:FAILURE Returns Unchanged with a reason; degrades, never fails.
// CEP:ASSUMES proof is the lane bounds proof for this op; footprint is the
//        region-class bitmask of ops the reorder would cross.
// CEP:COST O(1) per shape after table lookup.
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a08
#[must_use]
pub fn coalesce(
    op: &VectorMemOp,
    proof: Option<&BoundsProof>,
    reordered_across_footprint: u64,
    alias: &AliasFacts,
    hierarchy: &MemoryHierarchy,
    fs: &FaultSuppress,
) -> GscRecipe {
    if op.surface.is_pinned() {
        return GscRecipe::Unchanged(GscRejectReason::PinnedMemory);
    }
    match extract_shape(op) {
        Shape::Rejected(reason) => GscRecipe::Unchanged(GscRejectReason::ShapeRejected(reason)),
        Shape::Affine(affine) => coalesce_affine(
            op,
            &affine,
            proof,
            reordered_across_footprint,
            alias,
            hierarchy,
            fs,
        ),
        Shape::Indexed(indexed) => coalesce_indexed(
            op,
            &indexed,
            proof,
            reordered_across_footprint,
            alias,
            hierarchy,
            fs,
        ),
    }
}

/// Recipe selection for well-formed affine shapes (design 6.3 matrix).
// CEP:WHAT Applies the affine rows of the recipe matrix.
// CEP:WHY Unit, small-factor, and splat strides have documented recipes;
//        other strides stay untouched by the rejection rule.
// CEP:STATUS complete
// CEP:FAILURE Returns Unchanged with the matrix reason.
// CEP:ASSUMES The shape is well-formed affine; footprint is the
//        region-class bitmask of ops the reorder would cross.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a09
#[must_use]
pub fn coalesce_affine(
    op: &VectorMemOp,
    affine: &crate::shape::AffineShape,
    proof: Option<&BoundsProof>,
    reordered_across_footprint: u64,
    alias: &AliasFacts,
    hierarchy: &MemoryHierarchy,
    fs: &FaultSuppress,
) -> GscRecipe {
    if affine.is_reference {
        // GC barrier law: reference-element coalescing elides per-lane load
        // barriers and is disabled until vector barrier sequences exist.
        return GscRecipe::Unchanged(GscRejectReason::ReferenceElements);
    }
    if affine.stride < 0 {
        return GscRecipe::Unchanged(GscRejectReason::StrideOutsideMatrix);
    }
    let e = u64::from(affine.elem_size);
    let stride = affine.stride as u64;
    let lanes = u64::from(op.lanes);
    let req = |stride_bytes: u64, full_span: u64| WideningRequest {
        elem_size: affine.elem_size,
        stride_bytes,
        full_span_bytes: full_span,
        lanes: op.lanes,
        mask: affine.mask,
        alignment: affine.alignment,
        is_reference: affine.is_reference,
    };
    if stride == 0 {
        return match widening_legality(&req(0, e), proof, fs) {
            WideningDecision::Legal { .. } => GscRecipe::BroadcastLoad,
            // Broadcast reads one mask-independent address, so the fault-
            // suppress route adds no coverage: refuse instead.
            WideningDecision::FaultSuppressLegal { .. } => {
                GscRecipe::Unchanged(GscRejectReason::NoBoundsProof)
            }
            WideningDecision::Refused(r) => GscRecipe::Unchanged(map_refusal(r)),
        };
    }
    if stride == e {
        return emit_wide(
            op,
            &req(e, lanes * e),
            proof,
            reordered_across_footprint,
            alias,
            fs,
        );
    }
    let k = stride / e;
    if stride % e == 0 && (2..=4).contains(&k) {
        // Deinterleave applies to loads: a wide store would write the
        // inter-element holes, which no recipe in design 6.3 defines.
        if op.is_store {
            return GscRecipe::Unchanged(GscRejectReason::StoreStrideNotCoalescable);
        }
        if hierarchy.cache.is_none() {
            return GscRecipe::Unchanged(GscRejectReason::MissingHierarchyEntry);
        }
        let span = k * lanes * e;
        return match widening_legality(&req(stride, span), proof, fs) {
            WideningDecision::Legal {
                covered_lanes,
                blend_tail_lanes,
            } => GscRecipe::Deinterleave {
                factor: k as u32,
                covered_lanes,
                blend_tail_lanes,
            },
            WideningDecision::FaultSuppressLegal {
                recovery_spill_slots,
            } => GscRecipe::FaultSuppressWide {
                lanes: op.lanes,
                is_store: op.is_store,
                mask_test: true,
                recovery_spill_slots,
            },
            WideningDecision::Refused(r) => GscRecipe::Unchanged(map_refusal(r)),
        };
    }
    GscRecipe::Unchanged(GscRejectReason::StrideOutsideMatrix)
}

/// Recipe selection for valid indexed shapes (design 6.3 matrix, indexed
/// row): gather/scatter retained, compare-and-select where modeled
/// favorable, or the wide path over a proven contiguous index.
// CEP:WHAT Applies the indexed row of the recipe matrix.
// CEP:WHY Indexed shapes keep per-element semantics unless a contiguous
//        index proof or a modeled recipe upgrades them.
// CEP:STATUS complete
// CEP:FAILURE Returns retained recipes or Unchanged; never guesses lanes.
// CEP:ASSUMES contiguous_index carries a proven idx[i] = base + i fact.
// CEP:COST O(1) after table lookup.
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a10
#[must_use]
pub fn coalesce_indexed(
    op: &VectorMemOp,
    indexed: &crate::shape::IndexedShape,
    proof: Option<&BoundsProof>,
    reordered_across_footprint: u64,
    alias: &AliasFacts,
    hierarchy: &MemoryHierarchy,
    fs: &FaultSuppress,
) -> GscRecipe {
    let retained = if op.is_store {
        GscRecipe::ScatterRetained
    } else {
        GscRecipe::GatherRetained
    };
    if indexed.is_reference {
        // Per-lane barriers survive retention; only coalescing is banned.
        return retained;
    }
    if indexed.contiguous_index {
        let e = u64::from(indexed.elem_size);
        let lanes = u64::from(op.lanes);
        let req = WideningRequest {
            elem_size: indexed.elem_size,
            stride_bytes: e,
            full_span_bytes: lanes * e,
            lanes: op.lanes,
            mask: indexed.mask,
            alignment: indexed.alignment,
            is_reference: indexed.is_reference,
        };
        return emit_wide(op, &req, proof, reordered_across_footprint, alias, fs);
    }
    let Some(unit) = hierarchy.gs_unit else {
        return GscRecipe::Unchanged(GscRejectReason::MissingHierarchyEntry);
    };
    if op.is_store {
        return retained;
    }
    let Some(speedup) = unit.compare_select_speedup else {
        return GscRecipe::Unchanged(GscRejectReason::CompareSelectUnmodeled);
    };
    if speedup > 1.0
        && unit.compare_select_cost_cycles(op.lanes) < Some(unit.gather_cost_cycles(op.lanes))
    {
        return GscRecipe::CompareSelect;
    }
    retained
}

/// Emits the wide load/store recipe from a widening verdict, running the
/// scatter-ordering gate for stores (design 6.3, invariant 3): a wide store
/// reorders element writes, so stores additionally need an ordering legality
/// route and are refused with [`GscRejectReason::ReorderingUnsafe`] when
/// [`OrderingLegality::Unsafe`] holds; the versioned-guard route is
/// recorded in the [`GscRecipe::WideStore`] recipe.
// CEP:WHAT Emits WideLoad, WideStore, or the fault-suppress variant.
// CEP:WHY Unit-stride affine and contiguous indexed shapes share the wide
//        path; stores additionally need ordering legality.
// CEP:STATUS complete
// CEP:FAILURE Returns Unchanged on any refusal or unsafe reordering.
// CEP:ASSUMES The request describes the widened range of the recipe;
//        footprint is the region-class bitmask of ops the reorder would
//        cross.
// CEP:COST O(1) plus O(bits) ordering-legality scan for stores.
// CEP:EVIDENCE cargo test -p vortex-camt
fn emit_wide(
    op: &VectorMemOp,
    req: &WideningRequest,
    proof: Option<&BoundsProof>,
    reordered_across_footprint: u64,
    alias: &AliasFacts,
    fs: &FaultSuppress,
) -> GscRecipe {
    match widening_legality(req, proof, fs) {
        WideningDecision::Legal {
            covered_lanes,
            blend_tail_lanes,
        } => {
            if op.is_store {
                // Scatter-ordering gate (design 6.3, invariant 3): coalescing
                // a scatter into a wide store reorders element writes.
                match scatter_ordering_legality(op.region, reordered_across_footprint, alias) {
                    OrderingLegality::Provable => GscRecipe::WideStore {
                        lanes: covered_lanes,
                        versioning_guard: false,
                    },
                    OrderingLegality::VersionedGuard => GscRecipe::WideStore {
                        lanes: covered_lanes,
                        versioning_guard: true,
                    },
                    OrderingLegality::Unsafe => {
                        GscRecipe::Unchanged(GscRejectReason::ReorderingUnsafe)
                    }
                }
            } else {
                GscRecipe::WideLoad {
                    covered_lanes,
                    blend_tail_lanes,
                }
            }
        }
        WideningDecision::FaultSuppressLegal {
            recovery_spill_slots,
        } => GscRecipe::FaultSuppressWide {
            lanes: req.lanes,
            is_store: op.is_store,
            mask_test: true,
            recovery_spill_slots,
        },
        WideningDecision::Refused(r) => GscRecipe::Unchanged(map_refusal(r)),
    }
}

/// Maps a widening refusal to the coalescing rejection reason.
// CEP:WHAT Converts widening refusals to GSC rejection reasons.
// CEP:WHY Unchanged recipes carry the documented refusal reason.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-camt
fn map_refusal(r: WideningRefusal) -> GscRejectReason {
    match r {
        WideningRefusal::ReferenceElements => GscRejectReason::ReferenceElements,
        WideningRefusal::Unaligned => GscRejectReason::Unaligned,
        WideningRefusal::NoBoundsProof => GscRejectReason::NoBoundsProof,
        WideningRefusal::PartialInteriorProof => GscRejectReason::PartialInteriorProof,
        WideningRefusal::ZeroCoverage => GscRejectReason::ZeroCoverage,
    }
}

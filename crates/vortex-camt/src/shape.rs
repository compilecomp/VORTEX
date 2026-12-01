// CEP:FILE crates/vortex-camt/src/shape.rs
// CEP:WHAT The vector memory-op shape algebra: AffineShape, IndexedShape,
//        MaskClass, the well-formedness predicate, and the rejection rule,
//        plus the shared alias-fact input type.
// CEP:WHY Design 6.2: an unrepresentable access is never transformed and
//        never guessed; extraction must be total and explicit about
//        rejection reasons.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE extract_shape never panics; unrepresentable inputs return
//        Shape::Rejected with a documented reason.
// CEP:ASSUMES Element types come from the verified ET-SoN type lattice.
// CEP:COST O(1) per vector memory op.
// CEP:EVIDENCE cargo test -p vortex-camt
//! Shape algebra and well-formedness (design 6.2).
//!
//! AffineShape m = (region r, invariant base b, stride sigma, element size
//! e, mask class, alignment a), well-formed iff b is loop-invariant, the
//! index is affine in one IV, and sigma is a concrete constant.
//! IndexedShape x = (region r, index-vector descriptor, element size e,
//! mask class, base provenance). Any vector memory op whose shape is
//! neither well-formed affine nor a valid indexed shape is rejected.

use vortex_ir::Type;

/// Mask classification of a vector memory op (design 6.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaskClass {
    /// Only trailing lanes may be masked off (loop tail pattern).
    Trailing,
    /// Masked lanes may occur anywhere in the vector.
    Interior,
}

/// Memory surface provenance. The static pinning rules of design 6.5
/// classify FFI-exposed, capability-pinned, and raw-pointer memory as
/// pinned: such memory is never coalesced and never re-laid-out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemorySurface {
    /// Managed heap objects.
    ManagedHeap,
    /// Memory reachable from FFI-exposed signatures.
    FfiExposed,
    /// Memory holding capability tokens.
    CapabilityPinned,
    /// Raw-pointer surfaces.
    RawPointerSurface,
}

impl MemorySurface {
    /// Whether the surface is pinned under the design 6.5 rules.
    // CEP:WHAT Reports surface pinning.
    // CEP:WHY Design 6.3 forbids coalescing over foreign-observer memory.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-camt
    #[must_use]
    pub fn is_pinned(self) -> bool {
        !matches!(self, MemorySurface::ManagedHeap)
    }
}

/// Source descriptor of the index vector of an indexed shape (design 6.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexSource {
    /// idx[i] is produced by an induction-variable stream.
    InductionVector,
    /// idx[i] is loaded from memory (pointer chasing).
    LoadedVector,
    /// Provenance unknown; the shape is rejected.
    DerivedUnknown,
}

/// Index form of a vector memory op.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexForm {
    /// addr_i = base + sigma * i with a concrete constant stride.
    Affine {
        /// Whether the base is loop-invariant (well-formedness requires it).
        base_invariant: bool,
        /// Concrete constant stride in bytes.
        stride: i64,
    },
    /// addr_i = base + idx[i] (gather/scatter form).
    Indexed {
        /// Source descriptor of idx[i].
        source: IndexSource,
    },
    /// The stride is symbolic; never representable.
    SymbolicStride,
    /// The index is not affine in one induction variable.
    NonAffine,
}

/// Why a shape was rejected (design 6.2 rejection rule).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RejectReason {
    /// The base is loop-variant.
    VariantBase,
    /// The stride is symbolic.
    SymbolicStride,
    /// The index is not affine in one induction variable.
    NonAffineIndex,
    /// The index-vector provenance is unknown.
    UnknownIndexSource,
    /// The element type is not a scalar or reference element.
    NonScalarElement,
    /// The op declares zero lanes.
    ZeroLanes,
}

/// A well-formed affine shape (design 6.2): the base is loop-invariant, the
/// index is affine in one IV, and the stride is a concrete constant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AffineShape {
    /// Region class from the alias subsystem.
    pub region: u32,
    /// Stride sigma in bytes; concrete by construction.
    pub stride: i64,
    /// Element size in bytes.
    pub elem_size: u32,
    /// True for reference (pointer or nominal) elements.
    pub is_reference: bool,
    /// Mask class.
    pub mask: MaskClass,
    /// Proven alignment in bytes.
    pub alignment: u32,
}

/// A valid indexed shape (design 6.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexedShape {
    /// Region class from the alias subsystem.
    pub region: u32,
    /// Element size in bytes.
    pub elem_size: u32,
    /// True for reference (pointer or nominal) elements.
    pub is_reference: bool,
    /// Mask class.
    pub mask: MaskClass,
    /// Proven alignment in bytes.
    pub alignment: u32,
    /// Source descriptor of idx[i].
    pub source: IndexSource,
    /// Proven idx[i] = base + i (unit-stride index stream).
    pub contiguous_index: bool,
}

/// Shape extraction result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// A well-formed affine shape.
    Affine(AffineShape),
    /// A valid indexed shape.
    Indexed(IndexedShape),
    /// Rejected under the design 6.2 rejection rule.
    Rejected(RejectReason),
}

/// Input descriptor of one vector memory op (design 6.2 domain).
#[derive(Debug, Clone)]
pub struct VectorMemOp {
    /// True for stores (the scatter side).
    pub is_store: bool,
    /// Element type from the ET-SoN lattice.
    pub element: Type,
    /// Mask class.
    pub mask: MaskClass,
    /// Memory surface.
    pub surface: MemorySurface,
    /// Index form.
    pub index: IndexForm,
    /// Region class.
    pub region: u32,
    /// Proven alignment in bytes; zero means unknown.
    pub alignment: u32,
    /// Vector length in lanes.
    pub lanes: u32,
    /// For indexed forms: proven idx[i] = base + i.
    pub index_proven_contiguous: bool,
}

/// Alias-analysis facts consumed per the design 6.8 interface contract:
/// region classes, MayAlias pairs, and versioning availability.
#[derive(Debug, Clone)]
pub struct AliasFacts {
    /// Number of region classes.
    pub region_classes: u32,
    /// Reported MayAlias pairs between distinct region classes.
    pub may_alias_pairs: Vec<(u32, u32)>,
    /// Whether the vectorization skeleton can supply a versioning check.
    pub versioning_available: bool,
}

impl AliasFacts {
    /// Whether two region classes may alias. Same class conservatively
    /// aliases: region-class soundness is inherited, never strengthened
    /// (design 6.6 invariant 3).
    // CEP:WHAT Answers the MayAlias query between region classes.
    // CEP:WHY Invariant 3 gates reordering on inherited alias facts.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Pairs are stored normalized as (min, max).
    // CEP:COST O(pairs).
    // CEP:EVIDENCE cargo test -p vortex-camt
    #[must_use]
    pub fn may_alias(&self, a: u32, b: u32) -> bool {
        a == b || self.may_alias_pairs.contains(&(a.min(b), a.max(b)))
    }
}

/// Natural size in bytes of a scalar or reference element; `None` for
/// aggregates, control, and state types (not representable elements).
// CEP:WHAT Classifies ET-SoN types into element sizes.
// CEP:WHY Shape extraction needs the element size e of design 6.2.
// CEP:STATUS complete
// CEP:FAILURE Returns None for non-element types; callers reject the shape.
// CEP:ASSUMES A 64-bit pointer model for reference elements.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-camt
#[must_use]
pub fn scalar_size(ty: &Type) -> Option<u32> {
    match ty {
        Type::Int8 | Type::UInt8 | Type::Bool => Some(1),
        Type::Int16 | Type::UInt16 => Some(2),
        Type::Int32 | Type::UInt32 | Type::Float32 => Some(4),
        Type::Int64 | Type::UInt64 | Type::Float64 => Some(8),
        Type::Ptr(_) | Type::Nominal(_) => Some(8),
        _ => None,
    }
}

/// Whether the type is a reference element for the GC barrier law
/// (design 6.3): pointers and opaque nominal types.
// CEP:WHAT Reports reference classification of an element type.
// CEP:WHY v1 restricts coalescing to primitive element types.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-camt
#[must_use]
pub fn is_reference_like(ty: &Type) -> bool {
    matches!(ty, Type::Ptr(_) | Type::Nominal(_))
}

/// Extracts the shape of one vector memory op (design 6.2 shape
/// extraction). Well-formedness: the base must be loop-invariant, the index
/// affine in one IV with a concrete constant stride, or the access must be
/// a valid indexed shape; anything else is rejected.
// CEP:WHAT Implements the shape well-formedness predicate and rejection rule.
// CEP:WHY Design red-team note 1: bogus shapes on loaded bases, indexed
//        addressing, and symbolic strides would miscompile.
// CEP:STATUS complete
// CEP:FAILURE Never fails; unrepresentable inputs return Shape::Rejected.
// CEP:ASSUMES The op carries alias-current region and alignment facts.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a05
#[must_use]
pub fn extract_shape(op: &VectorMemOp) -> Shape {
    let Some(size) = scalar_size(&op.element) else {
        return Shape::Rejected(RejectReason::NonScalarElement);
    };
    if op.lanes == 0 {
        return Shape::Rejected(RejectReason::ZeroLanes);
    }
    let is_ref = is_reference_like(&op.element);
    match op.index {
        IndexForm::Affine {
            base_invariant: true,
            stride,
        } => Shape::Affine(AffineShape {
            region: op.region,
            stride,
            elem_size: size,
            is_reference: is_ref,
            mask: op.mask,
            alignment: op.alignment,
        }),
        IndexForm::Affine {
            base_invariant: false,
            ..
        } => Shape::Rejected(RejectReason::VariantBase),
        IndexForm::Indexed {
            source: IndexSource::DerivedUnknown,
        } => Shape::Rejected(RejectReason::UnknownIndexSource),
        IndexForm::Indexed { source } => Shape::Indexed(IndexedShape {
            region: op.region,
            elem_size: size,
            is_reference: is_ref,
            mask: op.mask,
            alignment: op.alignment,
            source,
            contiguous_index: op.index_proven_contiguous,
        }),
        IndexForm::SymbolicStride => Shape::Rejected(RejectReason::SymbolicStride),
        IndexForm::NonAffine => Shape::Rejected(RejectReason::NonAffineIndex),
    }
}

// CEP:FILE crates/vortex-camt/src/dslo.rs
// CEP:WHAT Data-Structure Layout Optimization (design 6.5): static
//        affinity analysis, greedy cache-line packing, hot/cold
//        splitting, false-sharing clustering with restricted
//        replication, SOA array-of-planes conversion, the total static
//        pinning predicate, and descriptor layout versioning.
// CEP:WHY design.md 6.5: DSLO is static and type-level; legality is
//        decidable at type level with under-decided cases pinned, so no
//        runtime registry, no TOCTOU window, and no false-negative class
//        exist (invariant 5).
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every refusal returns a typed refusal; under-decided facts
//        pin the layout, never guess.
// CEP:ASSUMES Field facts come from ET-SoN effect tracking over
//        field-sensitive footprints; the profile counters are the owned
//        T0/T1 extensions (design 6.5) and are optional.
// CEP:COST O(F^2) affinity per type, O(F^2) greedy packing bound,
//        O(F log F) statement in the design cost model.
// CEP:EVIDENCE cargo test -p vortex-camt
//! Data-Structure Layout Optimization (design 6.5).
//!
//! Every transformation is static and type-level: field reordering,
//! hot/cold splitting as an allocation-time rewrite, intra-object
//! false-sharing elimination, and SOA conversion into a single
//! array-of-planes object. Layout versions live in the type descriptor,
//! not the object header; DSLO applies to new allocations only.

/// A tri-state analysis fact. `Undecided` reads as the conservative
/// true answer everywhere, which is what makes the pinning predicate
/// total with no false-negative class (design 6.6 invariant 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decided {
    /// The fact is established false.
    No,
    /// The fact is established true.
    Yes,
    /// The analysis cannot decide; consumers treat this as true.
    Undecided,
}

impl Decided {
    /// The conservative reading: true unless established false.
    // CEP:WHAT Applies the conservative reading of a tri-state fact.
    // CEP:WHY Invariant 5 requires under-decided cases to pin.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-camt
    #[must_use]
    pub fn is_yes_or_undecided(self) -> bool {
        !matches!(self, Decided::No)
    }
}

/// One field of a type under layout analysis (design 6.5 domain).
#[derive(Debug, Clone, Copy)]
pub struct FieldSpec {
    /// Field identity within the type.
    pub id: u32,
    /// Natural size in bytes.
    pub size_bytes: u32,
    /// Natural alignment in bytes (atomic-field alignment included).
    pub alignment_bytes: u32,
    /// Whether the field is accessed atomically.
    pub is_atomic: bool,
    /// Whether the field is a capability token.
    pub is_capability_token: bool,
    /// Whether the field carries offset assumptions (an atomic or
    /// capability-token field with offset dependencies); such a field
    /// pins the layout under the design 6.5 rules.
    pub offset_assumptions: bool,
    /// Whether the field holds references (GC-managed).
    pub is_reference: bool,
    /// Whether the field is a relaxed-semantics primitive with no
    /// ordering requirements (the replication type restriction).
    pub relaxed_semantics: bool,
    /// Whether the field is read-dominant (profile extension input).
    pub read_dominant: bool,
}

/// Static type-level facts consumed by DSLO legality (design 6.5).
#[derive(Debug, Clone)]
pub struct TypeFacts {
    /// Type identity.
    pub type_id: u32,
    /// Fields in declaration order.
    pub fields: Vec<FieldSpec>,
    /// Explicit-layout declaration (repr-attribute class).
    pub explicit_layout: Decided,
    /// FFI descriptor exposure, including types reachable from
    /// FFI-exposed signatures (UGB 6.7 rule).
    pub ffi_exposed: Decided,
    /// Raw-pointer or unsafe surface in the type's transitive uses.
    pub raw_pointer_uses: Decided,
    /// GC descriptor offset dependency.
    pub gc_descriptor_dependency: Decided,
    /// Live interior raw pointers (the SOA static rule).
    pub live_interior_raw_pointer: Decided,
    /// Whether the Dualis ledger assumption `no_new_uses(type)` is
    /// recorded for open-world recompilation.
    pub ledger_no_new_uses: bool,
    /// Whether the owned T0/T1 profile extensions (field co-access
    /// counters, writer-thread capture) are available.
    pub profile_extensions: bool,
}

/// The total static pinning predicate (design 6.5, invariant 5): a
/// layout is pinned iff an explicit-layout declaration, FFI descriptor
/// exposure (including reachability from FFI signatures), a raw-pointer
/// or unsafe surface in transitive uses, a GC descriptor offset
/// dependency, or an atomic/capability field with offset assumptions
/// applies. Under-decided facts pin.
// CEP:WHAT Implements the total static layout-pinning predicate.
// CEP:WHY Design red-team note 7: no runtime registry, no TOCTOU window,
//        no false-negative class; pinned layouts are never transformed.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the predicate is total over TypeFacts.
// CEP:ASSUMES Facts carry the type-level analysis result, Undecided
//        where the analysis cannot decide.
// CEP:COST O(fields).
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a16
#[must_use]
pub fn layout_pinned(t: &TypeFacts) -> bool {
    t.explicit_layout.is_yes_or_undecided()
        || t.ffi_exposed.is_yes_or_undecided()
        || t.raw_pointer_uses.is_yes_or_undecided()
        || t.gc_descriptor_dependency.is_yes_or_undecided()
        || t.fields.iter().any(|f| f.offset_assumptions)
}

/// Co-access facts for the affinity graph (design 6.5): static effect
/// tracking pairs, plus the optional owned profile counters.
#[derive(Debug, Clone, Default)]
pub struct CoAccessFacts {
    /// (field i, field j, window count) pairs co-touched within one
    /// basic-block window or loop body per field-sensitive footprints.
    pub static_windows: Vec<(u32, u32, u64)>,
    /// (field i, field j, count) pairs from the owned T0/T1 co-access
    /// counters; consulted only when the extensions are available.
    pub profile_pairs: Vec<(u32, u32, u64)>,
}

/// Adds one symmetric co-access weight with saturation.
// CEP:WHAT Accumulates one symmetric affinity weight.
// CEP:WHY The affinity graph is undirected; saturation keeps overflow
//        from distorting the greedy order.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; out-of-range field ids are ignored.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-camt
fn add_symmetric(w: &mut [Vec<u64>], i: u32, j: u32, n: u64) {
    let (a, b) = (i as usize, j as usize);
    if a != b && a < w.len() && b < w.len() {
        w[a][b] = w[a][b].saturating_add(n);
        w[b][a] = w[b][a].saturating_add(n);
    }
}

/// The affinity graph weights w(f_i, f_j) (design 6.5): static co-access
/// counts, plus the profile counters when the owned extensions are
/// available. O(F^2) per struct. Ties and absent profiles degrade
/// gracefully: static-only mode still reorders by static co-access.
// CEP:WHAT Builds the O(F^2) field affinity matrix.
// CEP:WHY Greedy line packing orders fields by affinity (design 6.5).
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; out-of-range pairs are ignored.
// CEP:ASSUMES field_count matches the field table of the type.
// CEP:COST O(F^2) space, O(E) accumulation.
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a17
#[must_use]
pub fn affinity_weights(
    field_count: usize,
    co_access: &CoAccessFacts,
    use_profiles: bool,
) -> Vec<Vec<u64>> {
    let mut w = vec![vec![0u64; field_count]; field_count];
    for (i, j, n) in &co_access.static_windows {
        add_symmetric(&mut w, *i, *j, *n);
    }
    if use_profiles {
        for (i, j, n) in &co_access.profile_pairs {
            add_symmetric(&mut w, *i, *j, *n);
        }
    }
    w
}

/// One placed field of the packed layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackedField {
    /// Field identity.
    pub id: u32,
    /// Byte offset from the object base (after the GC header).
    pub offset: u32,
}

/// The reordered layout (catalogue optimization 154).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackedLayout {
    /// Fields in final placement order with their offsets.
    pub fields: Vec<PackedField>,
    /// Record size rounded to the padding granularity.
    pub size_bytes: u32,
}

/// Greedy cache-line packing in affinity order (design 6.5
/// transformation 1): the chain starts at the field with the highest
/// total affinity and repeatedly takes the unplaced field with the
/// highest affinity to the last placed field (ties resolve to the
/// lowest field id, so the order is deterministic). Placement respects
/// natural alignment, atomic-field alignment, and the GC header offset;
/// the record size rounds to the line-size padding granularity.
// CEP:WHAT Implements greedy affinity-order cache-line packing.
// CEP:WHY Design 6.5 transformation 1 packs hot fields into shared
//        cache lines with statically decidable legality.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; alignment inputs of zero are clamped to one.
// CEP:ASSUMES affinity is the matrix from affinity_weights for these
//        fields; header_offset is the GC header size.
// CEP:COST O(F^2) selection bound; the affinity construction dominates.
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a18
#[must_use]
pub fn pack_lines(
    fields: &[FieldSpec],
    affinity: &[Vec<u64>],
    line_size: u32,
    header_offset: u32,
) -> PackedLayout {
    let n = fields.len();
    let mut placed = vec![false; n];
    let mut order: Vec<usize> = Vec::with_capacity(n);
    while order.len() < n {
        let mut pick = usize::MAX;
        let mut best_weight = 0u64;
        let mut best_id = u32::MAX;
        let last = order.last().copied();
        for i in 0..n {
            if placed[i] {
                continue;
            }
            let weight = match last {
                None => affinity
                    .get(i)
                    .map(|row| row.iter().sum())
                    .unwrap_or(0u64),
                Some(l) => affinity
                    .get(l)
                    .and_then(|row| row.get(i))
                    .copied()
                    .unwrap_or(0),
            };
            // Highest weight wins; ties resolve to the lowest field id.
            let better = pick == usize::MAX
                || weight > best_weight
                || (weight == best_weight && fields[i].id < best_id);
            if better {
                pick = i;
                best_weight = weight;
                best_id = fields[i].id;
            }
        }
        if pick == usize::MAX {
            break;
        }
        placed[pick] = true;
        order.push(pick);
    }
    let mut cursor = u64::from(header_offset);
    let mut out: Vec<PackedField> = Vec::with_capacity(n);
    for i in order {
        let f = &fields[i];
        let align = u64::from(f.alignment_bytes.max(1));
        let off = (cursor + align - 1) / align * align;
        out.push(PackedField {
            id: f.id,
            offset: off as u32,
        });
        cursor = off + u64::from(f.size_bytes.max(1));
    }
    let granularity = u64::from(line_size.max(1));
    let size = ((cursor + granularity - 1) / granularity * granularity) as u32;
    PackedLayout {
        fields: out,
        size_bytes: size,
    }
}

/// The hot/cold split plan (design 6.5 transformation 2): the object's
/// allocation site allocates the hot record and the cold record
/// together, so no new allocation point appears inside loops and both
/// records trace as one GC subgraph (two-cell object kind, GC 6.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotColdPlan {
    /// Fields of the hot record, in declaration order.
    pub hot_fields: Vec<u32>,
    /// Fields of the cold record, in declaration order.
    pub cold_fields: Vec<u32>,
    /// Always true: the split is allocation-time, never lazy.
    pub allocation_time: bool,
}

/// Hot/cold splitting (design 6.5 transformation 2): splits when the
/// hot set (fields touched in hot loop bodies per static effect
/// tracking) is a strict, non-empty subset. `None` when nothing splits.
// CEP:WHAT Decides the allocation-time hot/cold split.
// CEP:WHY Design 6.5 keeps vector legality and exception attribution by
//        splitting only at the single allocation site.
// CEP:STATUS complete
// CEP:FAILURE Returns None for empty or total hot sets.
// CEP:ASSUMES hot_ids carries the static effect-tracking result.
// CEP:COST O(fields + hot).
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a19
#[must_use]
pub fn split_hot_cold(fields: &[FieldSpec], hot_ids: &[u32]) -> Option<HotColdPlan> {
    let hot: Vec<u32> = fields
        .iter()
        .filter(|f| hot_ids.contains(&f.id))
        .map(|f| f.id)
        .collect();
    let cold: Vec<u32> = fields
        .iter()
        .filter(|f| !hot_ids.contains(&f.id))
        .map(|f| f.id)
        .collect();
    if hot.is_empty() || cold.is_empty() {
        return None;
    }
    Some(HotColdPlan {
        hot_fields: hot,
        cold_fields: cold,
        allocation_time: true,
    })
}

/// One per-line writer cluster (design 6.5 transformation 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineCluster {
    /// The writer-group identity this cluster belongs to.
    pub line_index: u32,
    /// Member field ids, in declaration order.
    pub fields: Vec<u32>,
    /// Whether the cluster pads to the line boundary so no other
    /// writer group shares the line.
    pub pad_to_line_boundary: bool,
}

/// The false-sharing elimination plan (design 6.5 transformation 3).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FalseSharingPlan {
    /// False when the profile extensions are absent: the false-sharing
    /// term is absent and the elimination is disabled.
    pub enabled: bool,
    /// Per-line writer clusters.
    pub clusters: Vec<LineCluster>,
    /// Fields replicated per thread.
    pub replicated_fields: Vec<u32>,
    /// Always true when enabled: coherence uses per-thread epoch
    /// counters, never a shared epoch word.
    pub per_thread_epochs: bool,
}

/// False-sharing elimination (design 6.5 transformation 3): per-line
/// writer clustering with padding to the line boundary, and read-mostly
/// field replication per thread restricted to relaxed-semantics
/// primitives (non-reference, no ordering requirements) that are
/// read-dominant, within the replication coherence threshold. Without
/// the owned profile extensions the elimination is disabled (static-only
/// fallback, design 6.5 Known Limitations).
// CEP:WHAT Plans writer clustering and restricted field replication.
// CEP:WHY Design red-team note 7: replication is a type-semantics
//        restriction, not a write-rate heuristic, and the epoch word
//        must not become a false-sharing point itself.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; without profiles the plan reports disabled.
// CEP:ASSUMES writer_groups maps field id to sampled last-writer group;
//        writer_threads is the sampled writer count.
// CEP:COST O(fields + groups).
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a20
#[must_use]
pub fn false_sharing_plan(
    fields: &[FieldSpec],
    writer_groups: &[(u32, u32)],
    writer_threads: u32,
    coherence_threshold_threads: u32,
    profiles_available: bool,
) -> FalseSharingPlan {
    if !profiles_available {
        return FalseSharingPlan {
            enabled: false,
            clusters: Vec::new(),
            replicated_fields: Vec::new(),
            per_thread_epochs: false,
        };
    }
    let mut groups: Vec<(u32, Vec<u32>)> = Vec::new();
    for f in fields {
        let Some(g) = writer_groups
            .iter()
            .find(|(id, _)| *id == f.id)
            .map(|(_, w)| *w)
        else {
            continue;
        };
        match groups.iter_mut().find(|(gw, _)| *gw == g) {
            Some((_, members)) => members.push(f.id),
            None => groups.push((g, vec![f.id])),
        }
    }
    let shared_line = groups.len() > 1;
    let clusters = groups
        .iter()
        .map(|(g, members)| LineCluster {
            line_index: *g,
            fields: members.clone(),
            pad_to_line_boundary: shared_line,
        })
        .collect();
    let replicated = fields
        .iter()
        .filter(|f| {
            f.relaxed_semantics
                && !f.is_reference
                && f.read_dominant
                && writer_threads <= coherence_threshold_threads
        })
        .map(|f| f.id)
        .collect();
    FalseSharingPlan {
        enabled: true,
        clusters,
        replicated_fields: replicated,
        per_thread_epochs: true,
    }
}

/// One plane of the array-of-planes object (design 6.5 transformation 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaneSpec {
    /// The field the plane carries.
    pub field: u32,
    /// Plane element size in bytes.
    pub element_size: u32,
    /// Slot of the plane base in the descriptor stride table.
    pub stride_table_slot: u32,
}

/// The SOA conversion plan (design 6.5 transformation 4): one
/// array-of-planes GC object with one header and F plane bases computed
/// from a stride table, keeping GC costs flat (one header, one barrier
/// domain, planes co-relocated).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoaPlan {
    /// One plane per uniformly accessed field.
    pub planes: Vec<PlaneSpec>,
    /// Object headers of the converted array; always one.
    pub object_headers: u32,
    /// Barrier domains; always one.
    pub barrier_domains: u32,
    /// The recorded Dualis ledger assumption.
    pub ledger_assumption: &'static str,
    /// Always true: DSLO applies to new allocations only; build-time
    /// snapshot objects keep their build layout.
    pub applies_to_new_allocations_only: bool,
}

/// The Dualis ledger assumption guarding open-world recompilation
/// against later loads touching the old type (design 6.5).
pub const SOA_LEDGER_ASSUMPTION: &str = "no_new_uses(type)";

/// Why SOA conversion was refused (design 6.5 legality).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoaRefusal {
    /// The layout is pinned (invariant 5).
    PinnedLayout,
    /// Live interior raw pointers exist (static rule).
    LiveInteriorRawPointer,
    /// The `no_new_uses(type)` ledger assumption is not recorded.
    LedgerAssumptionMissing,
    /// A plane element is a reference; planes are primitive-only.
    ReferenceElements,
    /// The accessed subset names no known field.
    UnknownField,
}

/// SOA conversion legality and plan (design 6.5 transformation 4):
/// converts arrays-of-struct with uniform field-subset access into a
/// single array-of-planes object, turning sigma = k*e shapes into
/// sigma = e for GSC (design 6.3) and the vectorizer's unit-stride
/// paths. Legality: no pinned layout, no live interior raw pointers,
/// the `no_new_uses(type)` ledger assumption, primitive element types.
// CEP:WHAT Decides SOA conversion into one array-of-planes object.
// CEP:WHY Design red-team note 8: one header, one barrier domain, one
//        relocation unit replace the F-header alternative.
// CEP:STATUS complete
// CEP:FAILURE Returns a typed SoaRefusal; nothing is transformed.
// CEP:ASSUMES accessed_fields is the uniform field subset of the vector
//        loops; type facts are current.
// CEP:COST O(fields * subset).
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a21
pub fn soa_plan(t: &TypeFacts, accessed_fields: &[u32]) -> Result<SoaPlan, SoaRefusal> {
    if layout_pinned(t) {
        return Err(SoaRefusal::PinnedLayout);
    }
    if t.live_interior_raw_pointer.is_yes_or_undecided() {
        return Err(SoaRefusal::LiveInteriorRawPointer);
    }
    if !t.ledger_no_new_uses {
        return Err(SoaRefusal::LedgerAssumptionMissing);
    }
    if accessed_fields.is_empty() {
        return Err(SoaRefusal::UnknownField);
    }
    let mut planes: Vec<PlaneSpec> = Vec::with_capacity(accessed_fields.len());
    for (slot, id) in accessed_fields.iter().enumerate() {
        let Some(f) = t.fields.iter().find(|f| f.id == *id) else {
            return Err(SoaRefusal::UnknownField);
        };
        if f.is_reference {
            return Err(SoaRefusal::ReferenceElements);
        }
        planes.push(PlaneSpec {
            field: f.id,
            element_size: f.size_bytes.max(1),
            stride_table_slot: slot as u32,
        });
    }
    Ok(SoaPlan {
        planes,
        object_headers: 1,
        barrier_domains: 1,
        ledger_assumption: SOA_LEDGER_ASSUMPTION,
        applies_to_new_allocations_only: true,
    })
}

/// The version a fresh type descriptor starts at; zero is reserved for
/// the unversioned build layout of snapshot heaps.
pub const INITIAL_LAYOUT_VERSION: u32 = 1;

/// Layout versioning state of one type descriptor (design 6.5): the
/// version lives in the descriptor, not the object header, so an
/// object's layout follows its descriptor and no GC header space is
/// consumed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DescriptorLayout {
    /// Current descriptor layout version.
    pub version: u32,
    /// Number of applied layout transformations.
    pub applied_transformations: u64,
}

impl Default for DescriptorLayout {
    /// Fresh descriptors start at [`INITIAL_LAYOUT_VERSION`].
    fn default() -> Self {
        Self {
            version: INITIAL_LAYOUT_VERSION,
            applied_transformations: 0,
        }
    }
}

/// Applies one layout transformation (design 6.5 layout versioning):
/// every applied transformation bumps the descriptor's layout version.
/// Saturating arithmetic keeps the version total on degenerate inputs.
// CEP:WHAT Bumps the descriptor layout version per transformation.
// CEP:WHY Invariant 6: accessors guard by descriptor-version compare
//        during transitional windows; Phoenix retires old-layout traffic.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; counters saturate.
// CEP:ASSUMES One call per applied transformation.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a22
pub fn apply_layout_transformation(layout: &mut DescriptorLayout) -> u32 {
    layout.applied_transformations = layout.applied_transformations.saturating_add(1);
    layout.version = layout.version.saturating_add(1);
    layout.version
}

/// Whether an accessor needs the descriptor-version guard (design 6.6
/// invariant 6): no accessor code executes against a descriptor version
/// it does not expect without a guard.
// CEP:WHAT Answers the transitional-window guard question.
// CEP:WHY Mixed-version access sites guard by descriptor-version compare.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES site_expected is the version the accessor was compiled
//        against; descriptor_version is the live descriptor version.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-camt
#[must_use]
pub fn access_guard_required(site_expected: u32, descriptor_version: u32) -> bool {
    site_expected != descriptor_version
}

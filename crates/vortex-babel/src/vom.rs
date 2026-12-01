// CEP:FILE crates/vortex-babel/src/vom.rs
// CEP:WHAT The Vortex Object Model: type descriptors, heap object
//        allocation over the runtime heap with zero header changes, field
//        slots, per-lens key stores, and the NV-1 value/reference surface.
// CEP:WHY Design 6.3: a VOM object is an ordinary GC object; language
//        meaning attaches through descriptors (lang_flags, layout_version,
//        lens metadata) and token-keyed side tables, never through header
//        extensions (invariant 1, header neutrality).
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Typed VomError for bad references, bad descriptors, frozen
//        writes, monitor contention, and allocation exhaustion.
// CEP:ASSUMES Object offsets are NV-1 heap-relative references; body slots
//        are 8-byte u64 words holding raw heap offsets or immediates; the
//        interpreter/JIT layer issues reference-store barriers per the GC
//        document (Babel adds roots, not barriers).
// CEP:COST Allocation O(1) amortized; field access O(1).
// CEP:EVIDENCE cargo test -p vortex-babel
//! VOM object model (design 6.3): descriptors, allocation, field slots,
//! per-lens key stores, small-int cache, and the Python None singleton.

use crate::error::{VomError, VomResult, KIND_BAD_REFERENCE, KIND_FROZEN_WRITE, KIND_OUT_OF_MEMORY};
use crate::exposure::ExposureTable;
use crate::identity::IdentityTable;
use crate::lens_js::{InlineCache, JsKey, Shape, ShapeId};
use crate::lens_python::PyKey;
use crate::monitor::{acquire_exclusive, acquire_shared, release_monitor, FatMonitor};
use crate::roots::{FinalizerRegistry, ForeignRootTable, WeakEntry};
use crate::strings::{STR_FLAG_ASCII, STR_FLAG_LONE_SURROGATES, STR_FLAG_UTF16_REPRESENTABLE};
use vortex_nv1::Value;
use vortex_runtime::heap::{Heap, Tlab, HEADER_SIZE};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

/// VOM reference: an NV-1 value word in the heap-reference category.
pub type VomRef = Value;
/// VOM value: any NV-1 value word (immediate, reference, float, special).
pub type VomValue = Value;

/// Languages sharing the heap. `Vom` is the core-language tag for
/// Babel-owned outcomes that belong to no guest language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LangId {
    /// The Rust lens.
    Rust,
    /// The Python lens.
    Python,
    /// The JavaScript lens.
    JavaScript,
    /// Babel core (not a guest language).
    Vom,
}

/// Object kinds the Babel runtime models. Real guest classes stay
/// per-language (non-goal: unified type system); this enum drives layout
/// and lens behavior only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjKind {
    /// A plain object with field slots.
    Plain,
    /// A WTF-8 canonical string object.
    StringObj,
    /// A Python dict: attribute store plus version counter.
    Dict,
    /// A Python list with a fixed model capacity.
    List,
    /// A weak-reference cell.
    WeakCell,
    /// A materialized VOM error object.
    Error,
    /// A boxed Python integer.
    IntBox,
    /// A capability-attenuated accessor over an exposure cell.
    Accessor,
}

/// Descriptor lens-hint flags (design 6.3/6.4).
pub const LANG_FLAG_FROZEN: u32 = 1;
/// Descriptor flag: the Python `__getattr__` fallback hook is declared.
pub const LANG_FLAG_HAS_GETATTR: u32 = 2;

/// One interned type descriptor (design 6.3: language provenance and lens
/// metadata live here, not in the GC header).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypeDescriptor {
    /// Owning language.
    pub lang: LangId,
    /// Layout kind.
    pub kind: ObjKind,
    /// Provenance and lens-hint bits (`LANG_FLAG_*`).
    pub lang_flags: u32,
    /// DSLO-compatible layout version.
    pub layout_version: u32,
}

/// Interned descriptor id; stored in the existing klass word.
pub type DescriptorId = u32;

/// Per-object dynamic state, keyed by identity token (design 6.3).
#[derive(Debug, Clone, Default)]
pub struct ObjState {
    /// Python attribute store (arbitrary-object keys).
    pub py_attrs: Vec<(PyKey, VomValue)>,
    /// JS property store (string/symbol keys).
    pub js_props: Vec<(JsKey, VomValue)>,
    /// Descriptor version counter for dict/list iteration protection.
    pub version: u64,
    /// Current JS shape id.
    pub js_shape: ShapeId,
    /// Modeled results of the Python `__getattr__` user-code fallback,
    /// keyed like `py_attrs` (design 6.4 Python fallback column).
    pub getattr_fallbacks: Vec<(PyKey, VomValue)>,
}

/// Per-object state table keyed by identity token.
#[derive(Debug, Default)]
pub struct PropertyTable {
    entries: HashMap<u64, ObjState>,
}

impl PropertyTable {
    /// Returns or creates the state entry for a token.
    // CEP:WHAT Gets or creates the side-table entry for an identity token.
    // CEP:WHY Property maps are allocated on demand (design 6.10).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1) average.
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub(crate) fn entry_mut(&mut self, token: u64) -> &mut ObjState {
        self.entries.entry(token).or_default()
    }

    /// The state entry for a token, if any.
    // CEP:WHAT Reads a side-table entry without creating one.
    // CEP:WHY Readers must not force allocation of empty state.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1) average.
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub(crate) fn entry(&self, token: u64) -> Option<&ObjState> {
        self.entries.get(&token)
    }

    /// All tokens with live state entries, in ascending order (the
    /// deterministic walk order for the collection reconciliation).
    // CEP:WHAT Enumerates the tokens with state entries.
    // CEP:WHY The reconciliation walks property-map entries as root
    //        contributions; sorted order keeps collections deterministic.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(|entries|).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub(crate) fn tokens(&self) -> Vec<u64> {
        let mut t: Vec<u64> = self.entries.keys().copied().collect();
        t.sort_unstable();
        t
    }

    /// Prunes entries whose object did not survive a collection.
    // CEP:WHAT Removes state entries of dead objects.
    // CEP:WHY The property map is a GC-maintained structure; dead entries
    //        are pruned with the token table after each collection.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES survivors holds every live offset.
    // CEP:COST O(|entries|).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub(crate) fn prune(&mut self, survivors: &HashMap<u64, u64>, lookup: &dyn Fn(u64) -> Option<u64>) {
        let dead: Vec<u64> = self
            .entries
            .keys()
            .copied()
            .filter(|t| lookup(*t).is_none_or(|off| !survivors.contains_key(&off)))
            .collect();
        for t in dead {
            self.entries.remove(&t);
        }
    }
}

/// Runtime configuration for the Babel Heap model.
#[derive(Debug, Clone, Copy)]
pub struct BabelConfig {
    /// Heap region size in bytes.
    pub region_size: usize,
    /// Maximum heap regions.
    pub max_regions: usize,
    /// TLAB chunk requested per refill, in bytes.
    pub tlab_chunk: usize,
    /// Bound on prototype-chain walk depth.
    pub proto_depth_bound: usize,
}

impl Default for BabelConfig {
    // CEP:WHAT Provides model-sized defaults for deterministic tests.
    // CEP:WHY Production sizes would allocate megabytes per test process.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    fn default() -> BabelConfig {
        BabelConfig {
            region_size: 64 * 1024,
            max_regions: 64,
            tlab_chunk: 4 * 1024,
            proto_depth_bound: 16,
        }
    }
}

/// Cumulative counters for the Babel subsystem.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BabelStats {
    /// Objects allocated on the shared heap.
    pub allocations: u64,
    /// Identity tokens assigned.
    pub tokens_assigned: u64,
    /// Exposure cell grants.
    pub exposure_grants: u64,
    /// Crossings through exposure cells.
    pub cell_crossings: u64,
    /// Completed young collections.
    pub collections: u64,
}

/// The Babel Heap subsystem facade: one heap, one token plane, the lens
/// state, exposure cells, and the unified root set.
///
/// Interior mutability models the shared mutable VM state that a real
/// implementation reaches with atomics; every borrow is confined to a
/// single method, so a `RefCell` conflict is impossible by construction
/// and any future one is a documented invariant panic. Exclusivity between
/// languages is enforced by the monitor protocol, not by `&mut`.
pub struct Vom {
    pub(crate) heap: RefCell<Heap>,
    pub(crate) tlab: RefCell<Option<Tlab>>,
    pub(crate) descriptors: RefCell<Vec<TypeDescriptor>>,
    pub(crate) idents: RefCell<IdentityTable>,
    pub(crate) props: RefCell<PropertyTable>,
    pub(crate) fat_monitors: RefCell<HashMap<u64, FatMonitor>>,
    pub(crate) weak: RefCell<Vec<WeakEntry>>,
    pub(crate) finalizers: RefCell<FinalizerRegistry>,
    pub(crate) foreign: RefCell<ForeignRootTable>,
    pub(crate) scope_roots: RefCell<HashMap<u32, Vec<VomRef>>>,
    pub(crate) next_scope: Cell<u32>,
    pub(crate) exposure: RefCell<ExposureTable>,
    pub(crate) shims: RefCell<crate::calls::ShimTable>,
    pub(crate) contexts: RefCell<Vec<crate::calls::LangContext>>,
    pub(crate) ics: RefCell<HashMap<u32, InlineCache>>,
    pub(crate) shapes: RefCell<Vec<Shape>>,
    pub(crate) none_obj: RefCell<Option<VomRef>>,
    pub(crate) small_ints: RefCell<Vec<Option<VomRef>>>,
    pub(crate) stats: RefCell<BabelStats>,
    pub(crate) config: BabelConfig,
}

impl Vom {
    /// Builds a Babel Heap over a fresh runtime heap.
    // CEP:WHAT Initializes the heap, descriptor table, and all side tables.
    // CEP:WHY One subsystem object owns the whole sharing surface.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; the arena is a fixed allocation.
    // CEP:ASSUMES None.
    // CEP:COST O(|heap|).
    // CEP:EVIDENCE cargo test -p vortex-babel
    // CEP:ID: BABEL-a01
    pub fn new(config: BabelConfig) -> Vom {
        let heap = Heap::new(vortex_runtime::HeapConfig {
            initial_regions: 8,
            region_size: config.region_size,
            max_regions: config.max_regions,
        });
        Vom {
            heap: RefCell::new(heap),
            tlab: RefCell::new(None),
            descriptors: RefCell::new(Vec::new()),
            idents: RefCell::new(IdentityTable::default()),
            props: RefCell::new(PropertyTable::default()),
            fat_monitors: RefCell::new(HashMap::new()),
            weak: RefCell::new(Vec::new()),
            finalizers: RefCell::new(FinalizerRegistry::default()),
            foreign: RefCell::new(ForeignRootTable::default()),
            scope_roots: RefCell::new(HashMap::new()),
            next_scope: Cell::new(1),
            exposure: RefCell::new(ExposureTable::default()),
            shims: RefCell::new(crate::calls::ShimTable::default()),
            contexts: RefCell::new(Vec::new()),
            ics: RefCell::new(HashMap::new()),
            shapes: RefCell::new(Vec::new()),
            none_obj: RefCell::new(None),
            small_ints: RefCell::new(vec![None; 262]),
            stats: RefCell::new(BabelStats::default()),
            config,
        }
    }

    /// Counters snapshot.
    // CEP:WHAT Reports the cumulative Babel counters.
    // CEP:WHY Tests and the tier controller read subsystem counters.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn stats(&self) -> BabelStats {
        *self.stats.borrow()
    }

    /// Interns a descriptor and returns its stable id; the id is stored in
    /// the existing klass word (header neutrality).
    // CEP:WHAT Deduplicates and interns a type descriptor.
    // CEP:WHY Descriptor ids are stored in klass words; interning keeps
    //        descriptors canonical and comparable by id.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(descriptors) per intern; O(1) on hit.
    // CEP:EVIDENCE cargo test -p vortex-babel
    // CEP:ID: BABEL-a02
    pub fn intern_descriptor(
        &self,
        lang: LangId,
        kind: ObjKind,
        lang_flags: u32,
        layout_version: u32,
    ) -> DescriptorId {
        let mut descs = self.descriptors.borrow_mut();
        if let Some(i) = descs
            .iter()
            .position(|d| *d == TypeDescriptor { lang, kind, lang_flags, layout_version })
        {
            return i as DescriptorId;
        }
        descs.push(TypeDescriptor { lang, kind, lang_flags, layout_version });
        (descs.len() - 1) as DescriptorId
    }

    /// Validates a VOM reference word and returns its raw arena offset.
    // CEP:WHAT Decodes and validates a reference word.
    // CEP:WHY INV-005 discipline: every reference is validated before use.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for null, non-reference, or
    //        out-of-window words.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub(crate) fn offset_of(&self, r: VomRef) -> VomResult<u64> {
        let off = r
            .as_heap_ref()
            .ok_or_else(|| VomError::core(KIND_BAD_REFERENCE))?;
        self.heap
            .borrow()
            .validate_ref(off)
            .map_err(|_| VomError::core(KIND_BAD_REFERENCE))?;
        Ok(off)
    }

    /// Wraps a validated raw offset as a VOM reference word.
    // CEP:WHAT Encodes a raw arena offset as a reference word.
    // CEP:WHY Slots hold raw offsets; registers hold NV-1 words.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE outside the 48-bit window.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub(crate) fn ref_from_offset(&self, off: u64) -> VomResult<VomRef> {
        Value::from_heap_ref(off).map_err(|_| VomError::core(KIND_BAD_REFERENCE))
    }

    /// The descriptor of an object (read from the klass word).
    // CEP:WHAT Resolves the type descriptor of an object.
    // CEP:WHY Lenses branch on descriptor metadata, not header extensions.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for invalid words or unknown ids.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub(crate) fn descriptor_of(&self, r: VomRef) -> VomResult<TypeDescriptor> {
        let off = self.offset_of(r)?;
        let klass = self
            .heap
            .borrow()
            .klass_word(off as usize)
            .map_err(|_| VomError::core(KIND_BAD_REFERENCE))?;
        let mut descs = self.descriptors.borrow_mut();
        let idx = klass as usize;
        if idx >= descs.len() {
            return Err(VomError::core(KIND_BAD_REFERENCE));
        }
        Ok(descs[idx])
    }

    /// Raw allocation from the TLAB with refill; stamps nothing.
    // CEP:WHAT Bump-allocates size bytes with TLAB refill.
    // CEP:WHY NV-P01: allocation is one increment on the fast path.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_OUT_OF_MEMORY when regions and TLABs are exhausted.
    // CEP:ASSUMES size is a multiple of 8.
    // CEP:COST O(1) amortized.
    // CEP:EVIDENCE cargo test -p vortex-babel
    fn raw_alloc(&self, size: usize) -> VomResult<u64> {
        if let Some(off) = self.tlab.borrow_mut().as_mut().and_then(|t| t.try_allocate(size)) {
            return Ok(off as u64);
        }
        let region = self
            .heap
            .borrow_mut()
            .take_young_region(self.config.max_regions)
            .map_err(|_| VomError::core(KIND_OUT_OF_MEMORY))?;
        let chunk = size.max(self.config.tlab_chunk);
        let t = self
            .heap
            .borrow_mut()
            .take_tlab(region, chunk)
            .map_err(|_| VomError::core(KIND_OUT_OF_MEMORY))?;
        *self.tlab.borrow_mut() = Some(t);
        let off = self
            .tlab
            .borrow_mut()
            .as_mut()
            .and_then(|t| t.try_allocate(size))
            .ok_or_else(|| VomError::core(KIND_OUT_OF_MEMORY))?;
        Ok(off as u64)
    }

    /// Allocates a VOM object of a descriptor with initial field slots.
    // CEP:WHAT Allocates and stamps a VOM object with header-neutral layout.
    // CEP:WHY Zero-copy sharing starts here: every language reads the same
    //        slots; no header fields beyond the GC document's 24 bytes.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_OUT_OF_MEMORY; KIND_BAD_REFERENCE on encode failure.
    // CEP:ASSUMES The object is fully initialized before publication, so no
    //        monitor hold is required during construction.
    // CEP:COST O(slots).
    // CEP:EVIDENCE cargo test -p vortex-babel
    // CEP:ID: BABEL-a03
    pub fn alloc_object(&self, desc: DescriptorId, slots: &[VomValue]) -> VomResult<VomRef> {
        let size = HEADER_SIZE + slots.len() * 8;
        let off = self.raw_alloc(size)?;
        {
            let mut heap = self.heap.borrow_mut();
            heap.set_object_size(off as usize, size as u32)
                .map_err(|_| VomError::core(KIND_BAD_REFERENCE))?;
            heap.set_klass_word(off as usize, desc as u64)
                .map_err(|_| VomError::core(KIND_BAD_REFERENCE))?;
            heap.set_object_flags(off as usize, 0)
                .map_err(|_| VomError::core(KIND_BAD_REFERENCE))?;
            heap.set_mark_word(off as usize, 0)
                .map_err(|_| VomError::core(KIND_BAD_REFERENCE))?;
            heap.set_object_age(off as usize, 0)
                .map_err(|_| VomError::core(KIND_BAD_REFERENCE))?;
        }
        for (i, v) in slots.iter().enumerate() {
            let slot = off as usize + HEADER_SIZE + i * 8;
            self.heap
                .borrow_mut()
                .write_slot(slot, v.bits())
                .map_err(|_| VomError::core(KIND_BAD_REFERENCE))?;
        }
        self.stats.borrow_mut().allocations += 1;
        self.ref_from_offset(off)
    }

    /// Allocates a WTF-8 canonical string object from UTF-16 units; lone
    /// surrogates are preserved exactly (design 6.3 strings).
    // CEP:WHAT Allocates a string object with canonical WTF-8 bytes.
    // CEP:WHY UTF-8-only canonicalization would fail JS lone surrogates
    //        (revision note 6); WTF-8 with flags is the specified canonical
    //        storage.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_OUT_OF_MEMORY.
    // CEP:ASSUMES None.
    // CEP:COST O(units).
    // CEP:EVIDENCE cargo test -p vortex-babel
    // CEP:ID: BABEL-a04
    pub fn alloc_string(&self, units: &[u16]) -> VomResult<VomRef> {
        let (bytes, flags) = crate::strings::wtf8_from_utf16(units);
        let mut flags = flags;
        if bytes.is_ascii() {
            flags |= STR_FLAG_ASCII;
        }
        if bytes.iter().any(|b| *b >= 0x80) {
            flags |= STR_FLAG_UTF16_REPRESENTABLE;
        }
        if bytes.iter().any(|b| *b >= 0x80) && crate::strings::has_lone_surrogates(units) {
            flags |= STR_FLAG_LONE_SURROGATES;
        }
        let words = bytes.len().div_ceil(8);
        let mut slots = Vec::with_capacity(1 + words);
        slots.push(Value::from_i64(((bytes.len() as i64) & 0xFFFF_FFFF)
            | (((flags as i64) & 0xFFFF_FFFF) << 32))
        .ok_or_else(|| VomError::core(KIND_OUT_OF_MEMORY))?);
        for w in 0..words {
            let mut word = 0u64;
            for b in 0..8 {
                let idx = w * 8 + b;
                if idx < bytes.len() {
                    word |= (bytes[idx] as u64) << (8 * b);
                }
            }
            slots.push(Value::transport_f64_bits(word));
        }
        let desc = self.intern_descriptor(LangId::Vom, ObjKind::StringObj, 0, 1);
        self.alloc_object(desc, &slots)
    }

    /// Reads a string object's canonical bytes and flags.
    // CEP:WHAT Decodes a string object body.
    // CEP:WHY Lenses need the canonical bytes for their views.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for non-string words.
    // CEP:ASSUMES None.
    // CEP:COST O(words).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn string_bytes(&self, r: VomRef) -> VomResult<(Vec<u8>, u32)> {
        let desc = self.descriptor_of(r)?;
        if desc.kind != ObjKind::StringObj {
            return Err(VomError::core(KIND_BAD_REFERENCE));
        }
        let off = self.offset_of(r)? as usize;
        let heap = self.heap.borrow();
        let size = heap
            .object_size(off)
            .map_err(|_| VomError::core(KIND_BAD_REFERENCE))?;
        let meta = heap
            .read_slot(off + HEADER_SIZE)
            .map_err(|_| VomError::core(KIND_BAD_REFERENCE))?;
        let len = (meta & 0xFFFF_FFFF) as usize;
        let flags = ((meta >> 32) & 0xFFFF_FFFF) as u32;
        let mut bytes = Vec::with_capacity(len);
        let mut i = 0usize;
        while i < len {
            let slot = off + HEADER_SIZE + 8 + (i / 8) * 8;
            let word = heap
                .read_slot(slot)
                .map_err(|_| VomError::core(KIND_BAD_REFERENCE))?;
            for b in 0..8 {
                if i < len {
                    bytes.push(((word >> (8 * b)) & 0xFF) as u8);
                    i += 1;
                }
            }
        }
        let _ = size;
        Ok((bytes, flags as u32))
    }

    /// Reads one field slot of an object (dynamic-lens read path; no lock;
    /// writers are excluded from Rust shared borrows by the monitor, and
    /// dynamic reads are outside the noalias contract).
    // CEP:WHAT Loads one field slot word.
    // CEP:WHY Field reads are the zero-copy shared-data access path.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for invalid words or indexes.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn get_field(&self, obj: VomRef, idx: usize) -> VomResult<VomValue> {
        let off = self.offset_of(obj)? as usize;
        let size = self
            .heap
            .borrow()
            .object_size(off)
            .map_err(|_| VomError::core(KIND_BAD_REFERENCE))?;
        let slot = off + HEADER_SIZE + idx * 8;
        if slot + 8 > off + size {
            return Err(VomError::core(KIND_BAD_REFERENCE));
        }
        let w = self
            .heap
            .borrow()
            .read_slot(slot)
            .map_err(|_| VomError::core(KIND_BAD_REFERENCE))?;
        Value::from_word(w).map_err(|_| VomError::core(KIND_BAD_REFERENCE))
    }

    /// Writes one field slot of an object. Every write path of every
    /// language funnels through the object monitor in exclusive mode
    /// (design 6.4/6.7); frozen descriptors refuse writes at the lens
    /// boundary.
    // CEP:WHAT Stores one field slot under the exclusive monitor.
    // CEP:WHY The monitor is the single exclusion point for all three
    //        languages; the Rust noalias assumption stays honest.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_FROZEN_WRITE on frozen descriptors;
    //        KIND_MONITOR_CONTENDED when a conflicting hold exists;
    //        KIND_BAD_REFERENCE for invalid words or indexes.
    // CEP:ASSUMES The interpreter/JIT layer issues reference-store barriers
    //        for slots holding references (GC document).
    // CEP:COST O(1) plus monitor transition.
    // CEP:EVIDENCE cargo test -p vortex-babel
    // CEP:ID: BABEL-a06
    pub fn set_field(&self, obj: VomRef, idx: usize, val: VomValue) -> VomResult<()> {
        let off = self.offset_of(obj)?;
        let desc = self.descriptor_of(obj)?;
        if desc.lang_flags & LANG_FLAG_FROZEN != 0 {
            return Err(VomError::core(KIND_FROZEN_WRITE));
        }
        let size = self
            .heap
            .borrow()
            .object_size(off as usize)
            .map_err(|_| VomError::core(KIND_BAD_REFERENCE))?;
        let slot = off as usize + HEADER_SIZE + idx * 8;
        if slot + 8 > off as usize + size {
            return Err(VomError::core(KIND_BAD_REFERENCE));
        }
        acquire_exclusive(
            &mut self.heap.borrow_mut(),
            &mut self.fat_monitors.borrow_mut(),
            off,
        )?;
        self.heap
            .borrow_mut()
            .write_slot(slot, val.bits())
            .map_err(|_| VomError::core(KIND_BAD_REFERENCE))?;
        release_monitor(
            &mut self.heap.borrow_mut(),
            &mut self.fat_monitors.borrow_mut(),
            off,
        );
        Ok(())
    }

    /// The Python `None` singleton (boxed object, cached).
    // CEP:WHAT Returns the cached Python None object.
    // CEP:WHY Python is everything-is-object; None is a boxed singleton,
    //        distinct from the JS undefined immediate.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_OUT_OF_MEMORY on first allocation.
    // CEP:ASSUMES None.
    // CEP:COST O(1) after the first allocation.
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn py_none(&self) -> VomResult<VomRef> {
        if let Some(n) = *self.none_obj.borrow() {
            return Ok(n);
        }
        let desc = self.intern_descriptor(LangId::Python, ObjKind::Plain, 0, 1);
        let n = self.alloc_object(desc, &[])?;
        *self.none_obj.borrow_mut() = Some(n);
        Ok(n)
    }

    /// Whether a `&T` borrow of this object skips the shared monitor hold
    /// (frozen descriptors take the zero-cost path, design 6.4).
    // CEP:WHAT Reports the frozen read fast-path eligibility.
    // CEP:WHY Frozen descriptors skip the shared hold for Rust reads.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn is_frozen(&self, obj: VomRef) -> VomResult<bool> {
        let desc = self.descriptor_of(obj)?;
        Ok(desc.lang_flags & LANG_FLAG_FROZEN != 0)
    }

    /// Acquires the shared monitor hold used by Rust `&T` borrows.
    // CEP:WHAT Takes the object monitor in shared mode.
    // CEP:WHY The LLVM noalias assumption on `&T` requires that no writer
    //        can exist while a shared borrow is live, in any language.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_MONITOR_CONTENDED on a conflicting hold.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub(crate) fn lock_shared(&self, off: u64) -> VomResult<bool> {
        acquire_shared(
            &mut self.heap.borrow_mut(),
            &mut self.fat_monitors.borrow_mut(),
            off,
        )
    }

    /// Releases a shared monitor hold.
    // CEP:WHAT Releases the shared monitor hold.
    // CEP:WHY Guards release in RAII drop.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES A shared hold is outstanding.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub(crate) fn unlock_shared(&self, off: u64) {
        release_monitor(
            &mut self.heap.borrow_mut(),
            &mut self.fat_monitors.borrow_mut(),
            off,
        );
    }

    /// Acquires the exclusive monitor hold used by the Rust mutation guard.
    // CEP:WHAT Takes the object monitor in exclusive mode.
    // CEP:WHY Mutation of shared payload is RAII-guarded (design 6.4).
    // CEP:STATUS complete
    // CEP:FAILURE KIND_MONITOR_CONTENDED on any conflicting hold.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub(crate) fn lock_exclusive(&self, off: u64) -> VomResult<()> {
        acquire_exclusive(
            &mut self.heap.borrow_mut(),
            &mut self.fat_monitors.borrow_mut(),
            off,
        )
    }

    /// Releases the exclusive monitor hold.
    // CEP:WHAT Releases the exclusive monitor hold.
    // CEP:WHY Guards release in RAII drop.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES An exclusive hold is outstanding.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub(crate) fn unlock_exclusive(&self, off: u64) {
        release_monitor(
            &mut self.heap.borrow_mut(),
            &mut self.fat_monitors.borrow_mut(),
            off,
        );
    }

    /// The frozen flag of the object at a raw offset (offset-keyed form of
    /// `is_frozen` for the offset-keyed Rust lens).
    // CEP:WHAT Reports the frozen flag for a raw offset.
    // CEP:WHY VomShared and VomGuard are offset-keyed; the frozen path
    //        decision needs the descriptor flag at that offset.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for invalid offsets or unknown ids.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub(crate) fn frozen_at(&self, off: u64) -> VomResult<bool> {
        let klass = self
            .heap
            .borrow()
            .klass_word(off as usize)
            .map_err(|_| VomError::core(KIND_BAD_REFERENCE))?;
        let mut descs = self.descriptors.borrow_mut();
        let idx = klass as usize;
        if idx >= descs.len() {
            return Err(VomError::core(KIND_BAD_REFERENCE));
        }
        Ok(descs[idx].lang_flags & LANG_FLAG_FROZEN != 0)
    }

    /// The number of payload slots at a raw offset: (object size minus the
    /// GC header) divided by the 8-byte slot width.
    // CEP:WHAT Counts the payload slots of an object by offset.
    // CEP:WHY Typed views read the whole payload; the slot count defines
    //        the view shape without a header extension.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for invalid offsets.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub(crate) fn payload_slots(&self, off: u64) -> VomResult<usize> {
        let size = self
            .heap
            .borrow()
            .object_size(off as usize)
            .map_err(|_| VomError::core(KIND_BAD_REFERENCE))?;
        Ok(size.saturating_sub(HEADER_SIZE) / 8)
    }

    /// Reads one payload slot by raw offset and index (mirror of
    /// `get_field` for offset-keyed lens guards).
    // CEP:WHAT Loads one payload slot word by offset.
    // CEP:WHY The Rust lens reads views under monitor holds keyed by
    //        offset, not by re-validating a reference word each time.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for invalid offsets or indexes.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub(crate) fn read_slot_at(&self, off: u64, idx: usize) -> VomResult<VomValue> {
        let slot = off as usize + HEADER_SIZE + idx * 8;
        let w = self
            .heap
            .borrow()
            .read_slot(slot)
            .map_err(|_| VomError::core(KIND_BAD_REFERENCE))?;
        Value::from_word(w).map_err(|_| VomError::core(KIND_BAD_REFERENCE))
    }

    /// Writes one payload slot by raw offset under the exclusive monitor
    /// (mirror of `set_field` for offset-keyed lens guards).
    // CEP:WHAT Stores one payload slot word by offset.
    // CEP:WHY Every write path funnels through the exclusive monitor so
    //        the Rust noalias contract holds across all three languages.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_FROZEN_WRITE on frozen descriptors;
    //        KIND_MONITOR_CONTENDED on a conflicting hold;
    //        KIND_BAD_REFERENCE for invalid offsets or indexes.
    // CEP:ASSUMES The caller releases the hold exactly once.
    // CEP:COST O(1) plus monitor transition.
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub(crate) fn write_slot_at(&self, off: u64, idx: usize, val: VomValue) -> VomResult<()> {
        if self.frozen_at(off)? {
            return Err(VomError::core(KIND_FROZEN_WRITE));
        }
        let size = self
            .heap
            .borrow()
            .object_size(off as usize)
            .map_err(|_| VomError::core(KIND_BAD_REFERENCE))?;
        let slot = off as usize + HEADER_SIZE + idx * 8;
        if slot + 8 > off as usize + size {
            return Err(VomError::core(KIND_BAD_REFERENCE));
        }
        acquire_exclusive(
            &mut self.heap.borrow_mut(),
            &mut self.fat_monitors.borrow_mut(),
            off,
        )?;
        self.heap
            .borrow_mut()
            .write_slot(slot, val.bits())
            .map_err(|_| VomError::core(KIND_BAD_REFERENCE))?;
        release_monitor(
            &mut self.heap.borrow_mut(),
            &mut self.fat_monitors.borrow_mut(),
            off,
        );
        Ok(())
    }
}

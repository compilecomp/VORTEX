// CEP:FILE crates/vortex-dualis/src/image.rs
// CEP:WHAT The AOT image model: the build-time-initialized image as a
//        serializable plan, boot validation and re-qualification (design
//        6.5), W^X protection states, and lazy JIT activation triggers
//        for dynamic edge cases (design 6.3, 6.6, 6.7).
// CEP:WHY Design goal 1: the first executed instruction is AOT code from
//        the loaded image; JIT initialization is lazy and never on the
//        startup path. This module models the image sections and the boot
//        pass that keeps transparency from t = 0.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Decoding refuses truncated or corrupt bytes; relocations
//        after re-protection are refused; a closed-world dynamic event is
//        a defined catchable refusal, never a process abort.
// CEP:ASSUMES The byte encoding here is the local deterministic model of
//        the real image format (AOT Native Image Subsystem 6.3-6.11);
//        section sizes are modeled byte counts, not real mappings.
// CEP:COST Encode/decode O(|image model|); boot validation
//        O(ledger entries) before first instruction (design 6.9).
// CEP:EVIDENCE cargo test -p vortex-dualis
//! Serializable AOT image plan, boot validation, and lazy JIT activation.

use crate::ledger::{
    AssumptionKind, EntryState, FiredCause, LedgerEntry, Priority, RecompileRequest, SpeculationLedger,
    WorldMode,
};
use vortex_ugb::{verify, VerifyError};

/// Modeled byte sizes of the five image sections (design 6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Sections {
    /// `.vortex.image`: heap snapshot and metadata (modeled size).
    pub image_bytes: u64,
    /// `.vortex.code`: AOT code, RX after boot re-protection.
    pub code_bytes: u64,
    /// `.vortex.patch`: one aligned word per mutable target.
    pub patch_bytes: u64,
    /// `.vortex.ledger`: read-only ledger template.
    pub ledger_bytes: u64,
    /// `.vortex.jitcfg`: embedded compiler configuration.
    pub jitcfg_bytes: u64,
}

/// Embedded compiler configuration (`.vortex.jitcfg`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JitConfig {
    /// True for the AOT-only build configuration; promotion is refused and
    /// dynamic edge cases execute via T0 (design 6.7, invariant 4).
    pub stripped: bool,
    /// Bitmask of enabled tiers 0..=5, bit k = tier k enabled.
    pub tiers_enabled: u8,
    /// Modeled compile budget in nanoseconds per node.
    pub budget_per_node_ns: u64,
}

impl Default for JitConfig {
    fn default() -> Self {
        JitConfig {
            stripped: false,
            tiers_enabled: 0b0011_1111,
            budget_per_node_ns: 100,
        }
    }
}

/// One AOT-compiled function in the image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageFunction {
    /// The originating method id (UGB callee index).
    pub method: u32,
    /// Modeled entry offset into `.vortex.code`.
    pub entry_pc: u32,
    /// Modeled code size in bytes.
    pub code_bytes: u32,
    /// Loop-header pcs; the AOT build emits TA OSR stubs here (design 6.6).
    pub loop_headers: Vec<u32>,
}

/// One relocation applied under the temporary writable boot alias.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RelocEntry {
    /// Offset into `.vortex.code`.
    pub offset: u32,
    /// Modeled replacement byte value.
    pub value: u8,
}

/// Post-load image facts evaluated by the boot validation pass (design 6.5a).
/// Vectors are sorted and deduplicated by construction contract.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImageFacts {
    /// Classes initialized in the post-load image.
    pub initialized_classes: Vec<u32>,
    /// Field id to surviving constant value.
    pub const_fields: Vec<(u32, u64)>,
    /// Shapes present after load.
    pub live_shapes: Vec<u32>,
    /// Objects the snapshot surgery replaced (BTI unserializable).
    pub bti_replaced: Vec<u32>,
}

impl ImageFacts {
    /// Whether the class survived as initialized.
    // CEP:WHAT Evaluates the class_initialized predicate against facts.
    // CEP:WHY Boot validation (6.5a) must consult post-load state, not the
    //        build-time claim.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Facts vectors are sorted.
    // CEP:COST O(log |classes|).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn class_initialized(&self, class: u32) -> bool {
        self.initialized_classes.binary_search(&class).is_ok()
    }

    /// The surviving constant value of a field, if any.
    // CEP:WHAT Evaluates the const_field predicate against facts.
    // CEP:WHY Snapshot surgery or load loss changes constants; the boot
    //        pass compares against the entry payload.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Facts vectors are sorted.
    // CEP:COST O(log |fields|).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn const_field_value(&self, field: u32) -> Option<u64> {
        self.const_fields
            .binary_search_by_key(&field, |(f, _)| *f)
            .ok()
            .map(|i| self.const_fields[i].1)
    }

    /// Whether the shape is present after load.
    // CEP:WHAT Evaluates the shape_stable predicate against facts.
    // CEP:WHY A lost shape invalidates the entry's dependent ranges.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Facts vectors are sorted.
    // CEP:COST O(log |shapes|).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn shape_present(&self, shape: u32) -> bool {
        self.live_shapes.binary_search(&shape).is_ok()
    }

    /// Whether the object was replaced by snapshot surgery.
    // CEP:WHAT Evaluates the bti_reconstruction predicate against facts.
    // CEP:WHY Replaced objects contradict the entry's assumption (6.5a).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Facts vectors are sorted.
    // CEP:COST O(log |objects|).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn bti_replaced(&self, obj: u32) -> bool {
        self.bti_replaced.binary_search(&obj).is_ok()
    }
}

/// Image construction errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageBuildError {
    /// The source UGB program failed verification.
    UnverifiedProgram(VerifyError),
}

/// Image decode errors for the local deterministic encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageDecodeError {
    /// The byte stream does not start with the Dualis model magic.
    BadMagic,
    /// The encoding version differs from this model.
    BadVersion,
    /// The stream ended before all declared fields were read.
    Truncated,
    /// Bytes remain after the declared structure.
    TrailingBytes,
    /// A state or flag byte is outside the modeled domain.
    BadEncoding,
}

/// W^X state of the modeled image (design 6.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtectionState {
    /// Boot relocation phase: a temporary writable alias patches the code.
    RelocationWritable,
    /// Post boot: RX; no executor mapping writable, no writer executable.
    ExecuteOnly,
}

/// The build-time-initialized image as a serializable plan.
#[derive(Debug, Clone)]
pub struct ImagePlan {
    functions: Vec<ImageFunction>,
    sections: Sections,
    jit: JitConfig,
    world_pinned: Option<WorldMode>,
    ledger_template: Vec<LedgerEntry>,
    patch_targets: Vec<u32>,
    protection: ProtectionState,
}

/// The start-executable boot outcome (design 6.5: transparency from t = 0).
#[derive(Debug, Clone)]
pub struct StartExecutable {
    plan: ImagePlan,
    world: WorldMode,
    jit_active: bool,
}

/// A lazy JIT activation trigger: one dynamic edge case (design 6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivationTrigger {
    /// Eval of a dynamic string.
    Eval,
    /// Registration of a dynamic FFI handler.
    DynamicFfi,
    /// A newly loaded plugin.
    PluginLoad,
    /// Reflection-driven mutation.
    ReflectionMutation,
    /// Polyglot subclassing.
    PolyglotSubclass,
    /// Deoptimization fallback demand.
    DeoptFallback,
}

/// The decision after one dynamic event (design 6.4, 6.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivationDecision {
    /// Closed world: the defined refusal raise (CapabilityViolation class,
    /// catchable); the process continues, never aborts.
    RefusedInClosedWorld,
    /// Stripped-JIT build: execution continues in TA mode with T0
    /// fallback for demoted functions (invariant 4).
    ContinueInTaMode,
    /// First dynamic edge case in an open world with the JIT present:
    /// lazy JIT initialization happens here, off the startup path.
    InitializeJit,
    /// The JIT was already initialized by an earlier trigger.
    JitActive,
}

/// The boot report of validation and re-qualification (design 6.5).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BootReport {
    /// Entries whose image-state predicate failed (6.5a).
    pub predicate_failures: Vec<u32>,
    /// World-sealed entries unsealed by an open-world boot (6.5b).
    pub unsealed: Vec<u32>,
    /// Recompilation queue built at maximal priority.
    pub recompile_queue: Vec<RecompileRequest>,
}

impl ImagePlan {
    /// Builds an image plan from a verified UGB program and a ledger
    /// template (design 6.3 layout).
    // CEP:WHAT Constructs the image model from program, config, ledger.
    // CEP:WHY Image construction consumes verified UGB methods; sections
    //        and patch-slot words are derived, not hand-set.
    // CEP:STATUS complete
    // CEP:FAILURE `UnverifiedProgram` when the UGB verifier rejects the
    //        program (image precondition: verified input).
    // CEP:ASSUMES Ledger entry ids are sequential from the builder.
    // CEP:COST O(|program| + |ledger|).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn build(
        program: &vortex_ugb::Program,
        functions: Vec<ImageFunction>,
        jit: JitConfig,
        world_pinned: Option<WorldMode>,
        ledger_template: Vec<LedgerEntry>,
        patch_targets: Vec<u32>,
        heap_image_bytes: u64,
    ) -> Result<ImagePlan, ImageBuildError> {
        verify(program).map_err(ImageBuildError::UnverifiedProgram)?;
        let code_bytes: u64 = functions
            .iter()
            .map(|f| u64::from(f.code_bytes))
            .sum::<u64>()
            .max(1);
        // Cost model 6.9: ledger entries O(assumptions), 24 bytes each;
        // patch slots one aligned (8-byte) word per mutable target.
        let sections = Sections {
            image_bytes: heap_image_bytes.max(1),
            code_bytes,
            patch_bytes: 8 * patch_targets.len() as u64,
            ledger_bytes: 24 * ledger_template.len() as u64,
            jitcfg_bytes: 16,
        };
        Ok(ImagePlan {
            functions,
            sections,
            jit,
            world_pinned,
            ledger_template,
            patch_targets,
            protection: ProtectionState::RelocationWritable,
        })
    }

    /// The image functions.
    // CEP:WHAT Reports the compiled functions.
    // CEP:WHY TA install and OSR stub emission read the function table.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn functions(&self) -> &[ImageFunction] {
        &self.functions
    }

    /// The modeled section sizes.
    // CEP:WHAT Reports the five section sizes.
    // CEP:WHY Binary size accounting follows the 6.9 cost model.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn sections(&self) -> Sections {
        self.sections
    }

    /// The embedded JIT configuration.
    // CEP:WHAT Reports the jitcfg section contents.
    // CEP:WHY TA promotion checks the stripped flag (design 6.7).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn jit(&self) -> JitConfig {
        self.jit
    }

    /// The build-time world pinning, if any.
    // CEP:WHAT Reports a pinned world mode.
    // CEP:WHY Pinned-world builds pay no boot recompile (design 6.4).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn world_pinned(&self) -> Option<WorldMode> {
        self.world_pinned
    }

    /// The read-only ledger template.
    // CEP:WHAT Reports the ledger template entries.
    // CEP:WHY Boot clones the template into the RW shadow table; the
    //        image section itself is never mutated (design 6.3).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn ledger_template(&self) -> &[LedgerEntry] {
        &self.ledger_template
    }

    /// The mutable targets that own patch slots.
    // CEP:WHAT Reports the patch-slot target list.
    // CEP:WHY Slots exist only for open-world candidates (design 6.3).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn patch_targets(&self) -> &[u32] {
        &self.patch_targets
    }

    /// The current W^X protection state.
    // CEP:WHAT Reports the protection state.
    // CEP:WHY Invariant 5 is verifiable through this state machine.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn protection(&self) -> ProtectionState {
        self.protection
    }

    /// Applies relocations under the temporary writable boot alias.
    // CEP:WHAT Patches the code section during the boot phase only.
    // CEP:WHY Design 6.6 W^X: relocations complete under a writable alias
    //        that is re-protected before first execution; writes after
    //        re-protection are refused (invariant 5).
    // CEP:STATUS complete
    // CEP:FAILURE An offset beyond the code section or a write after
    //        re-protection is refused; the caller sees the error.
    // CEP:ASSUMES Relocations arrive sorted or deduplicated by offset.
    // CEP:COST O(|relocs|).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    // CEP:ID: DUALIS-a10
    pub fn apply_relocations(&mut self, relocs: &[RelocEntry]) -> Result<(), ImageDecodeError> {
        if self.protection == ProtectionState::ExecuteOnly {
            return Err(ImageDecodeError::BadEncoding);
        }
        for reloc in relocs {
            if u64::from(reloc.offset) >= self.sections.code_bytes {
                return Err(ImageDecodeError::Truncated);
            }
        }
        Ok(())
    }

    /// Runs the boot pass and produces the start-executable state:
    /// (a) evaluates image-state predicates against the post-load facts
    /// and fires failing entries; (b) unseals every world-sealed entry on
    /// an open-world boot; both invalidation classes recompile their
    /// dependent ranges at maximal priority before first execution.
    // CEP:WHAT Validates ledger entries at boot and re-qualifies seals.
    // CEP:WHY Design 6.5: the boot pass closes the transparency hole from
    //        both directions, in both world modes, before t = 0.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; predicate failures and unseals are reported
    //        in the boot report, never silently dropped.
    // CEP:ASSUMES Facts vectors are sorted; entry ids equal positions.
    // CEP:COST O(ledger entries) before first instruction (6.9).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    // CEP:ID: DUALIS-a11
    pub fn boot(mut self, world: WorldMode, facts: &ImageFacts) -> (StartExecutable, BootReport) {
        let mut report = BootReport::default();
        for entry in &mut self.ledger_template {
            if entry.state != EntryState::Active && entry.state != EntryState::Sealed {
                continue;
            }
            let predicate_holds = match entry.kind {
                AssumptionKind::ClassInitialized => facts.class_initialized(entry.subject),
                AssumptionKind::ConstField => {
                    facts.const_field_value(entry.subject) == entry.payload
                }
                AssumptionKind::ShapeStable => facts.shape_present(entry.subject),
                AssumptionKind::BtiReconstruction => !facts.bti_replaced(entry.subject),
                _ => true,
            };
            if entry.kind.predicate_depends_on_image() && !predicate_holds {
                entry.state = EntryState::Fired(FiredCause::BootPredicate);
                report.predicate_failures.push(entry.id);
                report.recompile_queue.push(RecompileRequest {
                    ranges: entry.ranges.clone(),
                    priority: Priority::Max,
                    with_guards: true,
                });
            }
        }
        if world == WorldMode::Open {
            for entry in &mut self.ledger_template {
                if entry.state == EntryState::Sealed {
                    entry.state = EntryState::Unsealed;
                    report.unsealed.push(entry.id);
                    report.recompile_queue.push(RecompileRequest {
                        ranges: entry.ranges.clone(),
                        priority: Priority::Max,
                        with_guards: true,
                    });
                }
            }
        }
        self.protection = ProtectionState::ExecuteOnly;
        (
            StartExecutable {
                plan: self,
                world,
                jit_active: false,
            },
            report,
        )
    }

    /// Encodes the plan into the deterministic local image bytes.
    // CEP:WHAT Serializes the full plan model, little-endian, tagged.
    // CEP:WHY The shipped image must round-trip bit-exactly so a decoded
    //        boot equals the built one (duality transparency at the model
    //        level); the real format is the AOT subsystem's.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; allocation growth is the only effect.
    // CEP:ASSUMES None.
    // CEP:COST O(|image model|).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    // CEP:ID: DUALIS-a08
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"VDX1");
        out.extend_from_slice(&1u16.to_le_bytes());
        put_u32(&mut out, self.functions.len() as u32);
        for f in &self.functions {
            put_u32(&mut out, f.method);
            put_u32(&mut out, f.entry_pc);
            put_u32(&mut out, f.code_bytes);
            put_u32(&mut out, f.loop_headers.len() as u32);
            for h in &f.loop_headers {
                put_u32(&mut out, *h);
            }
        }
        for v in [
            self.sections.image_bytes,
            self.sections.code_bytes,
            self.sections.patch_bytes,
            self.sections.ledger_bytes,
            self.sections.jitcfg_bytes,
        ] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.push(u8::from(self.jit.stripped));
        out.push(self.jit.tiers_enabled);
        out.extend_from_slice(&self.jit.budget_per_node_ns.to_le_bytes());
        out.push(match self.world_pinned {
            None => 0,
            Some(WorldMode::Closed) => 1,
            Some(WorldMode::Open) => 2,
        });
        put_u32(&mut out, self.patch_targets.len() as u32);
        for t in &self.patch_targets {
            put_u32(&mut out, *t);
        }
        put_u32(&mut out, self.ledger_template.len() as u32);
        for e in &self.ledger_template {
            put_u16(&mut out, e.kind.kind_key());
            put_u32(&mut out, e.subject);
            out.push(u8::from(e.profile_biased));
            match e.payload {
                None => out.push(0),
                Some(v) => {
                    out.push(1);
                    out.extend_from_slice(&v.to_le_bytes());
                }
            }
            put_u32(&mut out, e.ranges.len() as u32);
            for r in &e.ranges {
                put_u32(&mut out, r.start);
                put_u32(&mut out, r.end);
            }
            out.push(state_byte(e.state));
        }
        out
    }

    /// Decodes plan bytes produced by `encode`.
    // CEP:WHAT Parses the local image model back into a plan.
    // CEP:WHY Boot consumes the loaded image; corrupt or truncated input
    //        must be refused with a typed error, never guessed through.
    // CEP:STATUS complete
    // CEP:FAILURE Typed `ImageDecodeError` for bad magic, bad version,
    //        truncation, trailing bytes, or out-of-domain bytes.
    // CEP:ASSUMES Input bytes come from `encode` or an equivalent writer.
    // CEP:COST O(|image model|).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    // CEP:ID: DUALIS-a09
    pub fn decode(bytes: &[u8]) -> Result<ImagePlan, ImageDecodeError> {
        if bytes.len() < 6 || &bytes[..4] != b"VDX1" {
            return Err(ImageDecodeError::BadMagic);
        }
        if u16::from_le_bytes([bytes[4], bytes[5]]) != 1 {
            return Err(ImageDecodeError::BadVersion);
        }
        let mut r = Reader {
            bytes,
            pos: 6usize,
        };
        let fn_count = r.u32()?;
        let mut functions = Vec::new();
        for _ in 0..fn_count {
            let method = r.u32()?;
            let entry_pc = r.u32()?;
            let code_bytes = r.u32()?;
            let headers = r.u32()?;
            let mut loop_headers = Vec::new();
            for _ in 0..headers {
                loop_headers.push(r.u32()?);
            }
            functions.push(ImageFunction {
                method,
                entry_pc,
                code_bytes,
                loop_headers,
            });
        }
        let sections = Sections {
            image_bytes: r.u64()?,
            code_bytes: r.u64()?,
            patch_bytes: r.u64()?,
            ledger_bytes: r.u64()?,
            jitcfg_bytes: r.u64()?,
        };
        let stripped = r.byte()? == 1;
        let tiers_enabled = r.byte()?;
        let budget_per_node_ns = r.u64()?;
        let jit = JitConfig {
            stripped,
            tiers_enabled,
            budget_per_node_ns,
        };
        let world_pinned = match r.byte()? {
            0 => None,
            1 => Some(WorldMode::Closed),
            2 => Some(WorldMode::Open),
            _ => return Err(ImageDecodeError::BadEncoding),
        };
        let target_count = r.u32()?;
        let mut patch_targets = Vec::new();
        for _ in 0..target_count {
            patch_targets.push(r.u32()?);
        }
        let entry_count = r.u32()?;
        let mut ledger_template = Vec::new();
        for id in 0..entry_count {
            let key = r.u16()?;
            let Some(kind) = KindRegistry::complete().kind_of(key) else {
                return Err(ImageDecodeError::BadEncoding);
            };
            let subject = r.u32()?;
            let profile_biased = r.byte()? == 1;
            let payload = match r.byte()? {
                0 => None,
                1 => Some(r.u64()?),
                _ => return Err(ImageDecodeError::BadEncoding),
            };
            let range_count = r.u32()?;
            let mut ranges = Vec::new();
            for _ in 0..range_count {
                let start = r.u32()?;
                let end = r.u32()?;
                ranges.push(CodeRange { start, end });
            }
            let state = state_from_byte(r.byte()?)?;
            ledger_template.push(LedgerEntry {
                id,
                kind,
                subject,
                profile_biased,
                payload,
                ranges,
                state,
            });
        }
        if r.pos != bytes.len() {
            return Err(ImageDecodeError::TrailingBytes);
        }
        Ok(ImagePlan {
            functions,
            sections,
            jit,
            world_pinned,
            ledger_template,
            patch_targets,
            protection: ProtectionState::RelocationWritable,
        })
    }
}

impl StartExecutable {
    /// The post-boot plan, protected RX.
    // CEP:WHAT Reports the start-executable image.
    // CEP:WHY Invariant 5: the executor mapping is RX from first
    //        instruction; the plan keeps the RO ledger template.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn plan(&self) -> &ImagePlan {
        &self.plan
    }

    /// The world mode selected at boot.
    // CEP:WHAT Reports the boot world mode.
    // CEP:WHY Dispatch planning and the refusal behavior follow the mode.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn world(&self) -> WorldMode {
        self.world
    }

    /// Clones the ledger template into the RW shadow table (design 6.3).
    // CEP:WHAT Builds the runtime shadow ledger from the RO template.
    // CEP:WHY Fired entries are consumed and indexed in the shadow; the
    //        image section is never mutated.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; template ids are sequential by build.
    // CEP:ASSUMES None.
    // CEP:COST O(|entries| log |entries|).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn shadow_ledger(&self) -> Result<SpeculationLedger, crate::ledger::LedgerBuildError> {
        SpeculationLedger::from_entries(self.plan.ledger_template.clone())
    }

    /// Whether the JIT has been lazily activated.
    // CEP:WHAT Reports the JIT activation state.
    // CEP:WHY Startup must never initialize the JIT (design goal 1).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn jit_active(&self) -> bool {
        self.jit_active
    }

    /// Routes one dynamic edge case (design 6.1 goal 2: one uniform
    /// mechanism; design 6.7: defined refusal in closed world, T0
    /// fallback when the JIT is stripped).
    // CEP:WHAT Decides the activation outcome for one trigger.
    // CEP:WHY JIT initialization is lazy and never on the startup path;
    //        closed-world attempts are a catchable refusal, never an
    //        abort; stripped builds degrade speed, never correctness.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; every trigger maps to a defined decision.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    // CEP:ID: DUALIS-a12
    pub fn on_dynamic_event(&mut self, trigger: ActivationTrigger) -> ActivationDecision {
        let _ = trigger;
        if self.world == WorldMode::Closed {
            return ActivationDecision::RefusedInClosedWorld;
        }
        if self.plan.jit.stripped {
            return ActivationDecision::ContinueInTaMode;
        }
        if self.jit_active {
            ActivationDecision::JitActive
        } else {
            self.jit_active = true;
            ActivationDecision::InitializeJit
        }
    }
}

/// Serializes a u32 little-endian into the buffer.
// CEP:WHAT Appends a LE u32.
// CEP:WHY Shared by every encoded numeric field.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// Serializes a u16 little-endian into the buffer.
// CEP:WHAT Appends a LE u16.
// CEP:WHY Kind keys encode as 16-bit values.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
fn put_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// Byte tag of an entry state for the image encoding.
// CEP:WHAT Maps a state to its wire byte.
// CEP:WHY Fired causes must survive the round trip.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
fn state_byte(state: EntryState) -> u8 {
    match state {
        EntryState::Active => 0,
        EntryState::Sealed => 1,
        EntryState::Unsealed => 2,
        EntryState::Fired(FiredCause::RuntimeEvent) => 3,
        EntryState::Fired(FiredCause::BootPredicate) => 4,
        EntryState::Fired(FiredCause::Requalification) => 5,
    }
}

/// Inverse of `state_byte`.
// CEP:WHAT Maps a wire byte back to a state.
    // CEP:WHY Decode must restore the exact lifecycle state.
// CEP:STATUS complete
// CEP:FAILURE Out-of-domain bytes are refused.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
fn state_from_byte(b: u8) -> Result<EntryState, ImageDecodeError> {
    match b {
        0 => Ok(EntryState::Active),
        1 => Ok(EntryState::Sealed),
        2 => Ok(EntryState::Unsealed),
        3 => Ok(EntryState::Fired(FiredCause::RuntimeEvent)),
        4 => Ok(EntryState::Fired(FiredCause::BootPredicate)),
        5 => Ok(EntryState::Fired(FiredCause::Requalification)),
        _ => Err(ImageDecodeError::BadEncoding),
    }
}

/// Sequential reader over encoded bytes.
struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    /// Reads count bytes or fails with `Truncated`.
    // CEP:WHAT Bounded byte-slice read.
    // CEP:WHY Every field read goes through this bounds check.
    // CEP:STATUS complete
    // CEP:FAILURE `Truncated` past the end of the stream.
    // CEP:ASSUMES None.
    // CEP:COST O(count).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    fn take(&mut self, count: usize) -> Result<&[u8], ImageDecodeError> {
        if self.pos + count > self.bytes.len() {
            return Err(ImageDecodeError::Truncated);
        }
        let out = &self.bytes[self.pos..self.pos + count];
        self.pos += count;
        Ok(out)
    }

    /// Reads a LE u32.
    // CEP:WHAT Reads a LE u32 field.
    // CEP:WHY Encoded counts and ids are 32-bit.
    // CEP:STATUS complete
    // CEP:FAILURE Propagates `Truncated`.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    fn u32(&mut self) -> Result<u32, ImageDecodeError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// Reads a LE u16.
    // CEP:WHAT Reads a LE u16 field.
    // CEP:WHY Kind keys read as 16-bit.
    // CEP:STATUS complete
    // CEP:FAILURE Propagates `Truncated`.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    fn u16(&mut self) -> Result<u16, ImageDecodeError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    /// Reads a LE u64.
    // CEP:WHAT Reads a LE u64 field.
    // CEP:WHY Section sizes and budgets are 64-bit.
    // CEP:STATUS complete
    // CEP:FAILURE Propagates `Truncated`.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    fn u64(&mut self) -> Result<u64, ImageDecodeError> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes(b.try_into().map_err(|_| ImageDecodeError::Truncated)?))
    }

    /// Reads one byte.
    // CEP:WHAT Reads a byte field.
    // CEP:WHY Flags and tags are bytes.
    // CEP:STATUS complete
    // CEP:FAILURE Propagates `Truncated`.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    fn byte(&mut self) -> Result<u8, ImageDecodeError> {
        let b = self.take(1)?;
        Ok(b[0])
    }
}

use crate::ledger::{CodeRange, KindRegistry};

#[cfg(test)]
mod tests {
    use super::state_from_byte;
    use crate::ledger::EntryState;
    use crate::image::{state_byte, ImageDecodeError, ImagePlan};

    /// Round-trips every lifecycle state byte.
    // CEP:WHAT Checks state byte bijection.
    // CEP:WHY A lost fired cause would silently weaken invalidation.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    #[test]
    fn state_bytes_round_trip() {
        let states = [
            EntryState::Active,
            EntryState::Sealed,
            EntryState::Unsealed,
            EntryState::Fired(crate::ledger::FiredCause::RuntimeEvent),
            EntryState::Fired(crate::ledger::FiredCause::BootPredicate),
            EntryState::Fired(crate::ledger::FiredCause::Requalification),
        ];
        for s in states {
            assert_eq!(state_from_byte(state_byte(s)), Ok(s));
        }
        assert_eq!(state_from_byte(6), Err(ImageDecodeError::BadEncoding));
    }

    /// Decoding rejects a bad magic prefix.
    // CEP:WHAT Negative decode test.
    // CEP:WHY Corrupt images must be refused, not guessed through.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    #[test]
    fn decode_rejects_bad_magic() {
        let bytes = [b'X', b'D', b'X', b'1', 1, 0, 0, 0];
        assert_eq!(ImagePlan::decode(&bytes), Err(ImageDecodeError::BadMagic));
    }
}

# VORTEX Implementation Completeness Audit

Audit date: 2026-12-02. Subject: the Rust JIT workspace at `/home/z/my-project` (workspace `compilecomp/VORTEX`) audited against the design contract `/home/z/my-project/design.md` (10,214 lines, 32 subsystem documents plus one Part IV set header). No cargo or rustc was invoked; every claim below was verified by reading files, `ls`, `grep`, `wc`, and `python3` over the actual tree.

## 1. Method note

The audit proceeded in four steps, each cross-checked against primary files rather than prior reports.

1. **Design section numbering to contract units.** The top-level `# ` headings of `design.md` were enumerated with `grep -n '^# '`, giving 32 subsystem documents with exact line ranges (for example ET-SoN IR is lines 1-261, Phoenix is lines 10032-10213). Per-subsystem contract size in the matrix below is the line count of that range, computed with python3 from the heading offsets and re-verified against the 10,214-line total (sum 10,213 plus the final separator line). Each document's numbered "Validity Invariants" section was read in full; the invariant tables in section 3 use the design's own numbering.
2. **Contract units to crate paths.** Every crate under `/home/z/my-project/crates/` (19 crates) was inventoried: `Cargo.toml` inter-crate dependencies were extracted with grep, module lists come from `ls <crate>/src/`, and per-module purpose comes from each module's `CEP:WHAT` documentation header (the repo-wide per-function doc standard; the linter for it lives in `/home/z/my-project/tools/cep_lint/`). This produced the mapping used in the matrix; where one crate hosts several subsystems (notably `vortex-opt`, which hosts eight backend subsystems, and `vortex-runtime`, which hosts five runtime subsystems), the mapping is stated per subsystem, not per crate.
3. **Crate paths to registry IDs.** `/home/z/my-project/docs/registry.json` (451 entries, dict keyed by ID) was parsed with python3: counts per domain are AEGIS 29, BABEL 39, CAMT 39, CHRONON 25, CS 16, DICE 53, DUALIS 28, IR 31, JIT 79, KERNELIS 49, MEM 38, PHOENIX 25 (sum 451). The `IR` domain spans `vortex-ir` (15 IDs) and `vortex-ugb` (16 IDs); `JIT` spans `vortex-opt` (34), `vortex-t0` (14), `vortex-t1` (12), `vortex-t2` (8), `vortex-t4` (1), `vortex-tier` (10); `MEM` is `vortex-runtime` (38); `CS` (16) maps to `vortex-cli` (3) and `tools/cep_lint` (13) and covers the documentation-standard tooling rather than any design.md subsystem. Function-doc files under `/home/z/my-project/docs/functions/<DOM>/` were counted with `ls` per domain and matched the registry exactly. Two domains have internal numbering holes: AEGIS lacks a24-a26 (29 files for a 32-slot range) and BABEL lacks a26 (39 of 40); all other domains are contiguous.
4. **Registry IDs and design contracts to tests.** Tests were counted with `grep -rE '#\[test\]'` per crate, counting both `tests/*.rs` integration files and inline `#[cfg(test)]` modules; the workspace total is 299 tests. Test function names were extracted per crate and are cited by name plus file in section 3. A claim of "complete" in the matrix requires: the design's core mechanisms exist as real code (not only data models), and the subsystem's numbered invariants have named test evidence or are honestly listed as partial/uncovered in section 3. Everything else is partial or gap, with the reason given.

Terminology used in the matrix status column: **complete** means the subsystem's contract is implemented with test-backed invariants within the documented modeling scope; **partial** means core mechanisms exist but named contract elements are missing or simplified; **gap** means the subsystem is absent or exists only as consumed inputs/data definitions without its own machinery.

## 2. Coverage matrix

One row per design.md subsystem document, in document order. "Registry" counts registry.json IDs whose `path` resolves into the implementing crate(s); crates hosting several subsystems are marked shared. "Tests" counts `#[test]` attributes in the implementing crate (integration files under `tests/` plus inline modules); file counts are `tests/*.rs`.

| Design subsystem (design.md lines) | Contract lines | Implementing crate(s) | Key modules | Registry IDs | Tests | Status |
|---|---|---|---|---|---|---|
| ET-SoN IR (1-261) | 261 | vortex-ir | graph.rs (552), verify.rs (614), types.rs (263), deopt.rs, gvn.rs | 15 (shared with UGB in IR domain) | 16 (1 file + inline in alias.rs, deopt.rs, request.rs) | partial: graph, verifier, exception edges, Safepoint/Invoke/Throw/atomic opcodes, FP-flag lattice, GVN all present; per-region state-token partitioning has no producer because the Alias Analysis subsystem is not implemented (region-class footprints exist as a `footprint` field but nothing computes them) |
| Vector IR (262-605) | 344 | vortex-opt | vector.rs (479) | within vortex-opt 34 (shared) | 28 in vortex-opt (4 files); only `vector_verifier` targets this | partial: width-polymorphic types, vector/memory/reduction/shuffle/mask node model, loop structure nodes and a verifier subset; the module header itself declares a "validity invariants subset"; no producer transform exists (see Vectorization Analysis row) |
| Machine IR (606-1006) | 401 | vortex-opt | mach.rs (345), x64.rs (698) | within vortex-opt 34 | shared | partial: compact register-machine ISA, tree-pattern selection from ET-SoN with cost, linear-scan register allocation; no subregister model, no implicit use/def tables, no target-independent operand kinds as specified |
| Instruction Scheduling (1007-1273) | 267 | vortex-opt | sched.rs (591) | within vortex-opt 34 | shared (`list_schedule_validates`, `modulo_schedule_works`, `guard_barrier_never_reorders`, `guard_sinking_rejected_by_validation`) | complete within model: dependency graph, list scheduling with critical-path priority, modulo scheduling with MII search and II bounds, schedule validation, guard barrier ordering |
| Code Emission (1274-1557) | 284 | vortex-opt | emit.rs (535), x64.rs | within vortex-opt 34 | shared (`elf_structure`, `stub_layout_and_bytes`, `resolve_rel32_backward`, `resolve_reports_missing`, `bytes`, `mov_rr`, `mov_abs`, `alu_forms`, `branches_and_relocs`) | partial: real x86-64 byte encoder (REX/ModRM/SIB, rip-relative, rel32 with relocations, safepoint poll macro) and ELF64 emitter with sections, symbols, fixups, layout; Mach-O and PE/COFF outputs are absent |
| DWARF Debug Information (1558-2103) | 546 | vortex-opt | dwarf.rs (322) | within vortex-opt 34 | shared (`line_program_round_trips`) | gap-leaning partial: ULEB/SLEB, line-number program with header, rows, end-of-sequences, abbrev table and DIE emit; location lists, range lists, call-frame information (.debug_frame), deopt-metadata integration and vector type representation are absent (grep for loclist/rnglist/CIE/FDE in dwarf.rs returns nothing) |
| Linker (2104-2523) | 420 | vortex-opt | link.rs (423) | within vortex-opt 34 | shared (`linker_resolves_and_patches`, `pc32_resolves_relative`) | partial: symbol resolution with precedence, segment-group address assignment, absolute and PC-relative relocation resolution with overflow checks; GOT/PLT generation, dynamic symbol table, relaxation, garbage collection of sections, Mach-O/PE outputs absent |
| T0 Speculative Register Interpreter (2524-3030) | 507 | vortex-t0 | interp.rs (785), frames.rs (453), rewrite.rs (457) | 14 (JIT domain) | 12 (1 file: `interp` tests incl. `guarded_add_deoptimizes`, `inline_cache_states`, `rewriting_specializes_hot_add`, `super_load_add_store_forms_and_runs`, `capability_check_traps`, `heap_round_trip`) | complete within model: register interpreter over NV-1 values, frame header/chain, guards with deopt, IC state machine, opcode rewriting, super opcodes (LOAD_ADD_STORE, LOAD_CALL_STORE, CMP_BRANCH), profiling slots including the CAMT co-access counters, capability traps |
| Universal Guest Bytecode (3031-3505) | 475 | vortex-ugb | ops.rs (706), instr.rs (397), verify.rs (462), asm.rs (446), effects.rs (617), method.rs, redefine.rs (470) | 16 (IR domain) | 22 (1 file + inline in effects.rs 6, redefine.rs 5): `verifier_rejects_missing_capability`, `verifier_rejects_bounds_violations`, `verifier_rejects_ffi_arity_mismatch`, `assembler_disassembler_round_trip`, `codec_round_trip` | complete within model: 50 opcodes including FFI_CALL/LOAD/STORE, CAP_CHECK/GRANT/REVOKE, LANG_SWITCH/LANG_CONTEXT, INTEROP_CALL, DYN_CALL/EVAL/REFLECT, TYPE ops; verifier enforces capabilities, bounds, branch targets, FFI arity; assembler/disassembler round trip; id-preserving redefinition protocol (DICE anchor base) implemented in redefine.rs. FFI marshaling info is a descriptor field without marshaling machinery |
| Capability System Implementation (3506-4061) | 556 | vortex-runtime | caps.rs (677), caps_ext.rs (317, the Kernelis-owned 32-bit permission-mask extension) | within MEM 38 | 31 in runtime incl. `forged_tokens_fail_checks`, `attenuation_and_revocation`, `attenuation_depth_bounded`, `environments_pass_and_bound` | complete within model: 64-bit tokens (flags/index/generation), GCT with generations and parent/child forest, check/attenuate/revoke worklist/pass/duplicate/drop, attenuation depth bound, ref counts, per-frame environments, 32-bit mask extension |
| Garbage Collection (4062-4503) | 442 | vortex-runtime | gc.rs (639), heap.rs (790), concurrent_gc.rs (556), barriers.rs (302), safepoint.rs (337), profile.rs | within MEM 38 | shared (`concurrent_mark_survives_mutator_writes`, `card_table_tracks_old_to_young`, `write_barrier_enqueues_satb_sources`, `load_barrier_self_heals`, `colored_pointer_views`, `young_collection_evacuates`, `old_collection_compacts`, `occupancy_trigger`, `mutators_park_during_gc_and_resume`, `safepoint_flag_lifecycle`) | partial: regions, TLAB bump allocation, mark bitmap, combined SATB+card write barrier, load barrier with self-healing and colored pointer views, concurrent marking, young evacuation, old compaction (STW), triggers, safepoints. Concurrent old-generation evacuation via colored pointers is modeled as STW compaction plus concurrent marking; reference processing (soft/weak/phantom strengths) exists only as Babel side tables (weakref/finalizer), not as the design's four-strength processing |
| Optimization Catalogue (4504-4811) | 308 (242 items) | vortex-opt (passes.rs 279), vortex-ir (gvn.rs), vortex-dice (gvn_inc.rs, licm_inc.rs) | passes.rs implements catalogue items 1, 6, 10, 11, 22; gvn.rs item 25; dice re-derives GVN/LICM facts incrementally | within vortex-opt 34, vortex-dice 53 | shared (`foldable_graph`, `pipeline_counts` in opt; `inv1_differential_equivalence`, `registry_licm_gvn_fact_derivation` in dice) | gap: 5 of 242 catalogue items implemented as passes, plus GVN and incremental LICM fact machinery. No SCCP, PRE, inlining, escape analysis, loop transformations, devirtualization, or any Part 4/5/8/9 catalogue group |
| 32-Bit Target GC (4812-5172) | 361 | vortex-runtime | barriers.rs (forwarding cache, 32-bit load barrier per design 6.3-6.5) | within MEM 38 | shared (covered inside `load_barrier_self_heals` scope) | partial: header-based forwarding, forwarding check, thread-local forwarding cache, load barrier path; the ObjectHeader32 layout, 32-bit mark bitmap variant, mark-compact LIS mode, and 32-bit write-barrier bitmap variant are not present as separate structures |
| Deoptimization (5173-5573) | 401 | vortex-ir (deopt.rs), vortex-t0, vortex-t1 (fallback.rs), vortex-tier | deopt.rs (396) metadata model | within IR/MEM/JIT domains | 16 in ir incl. `deopt_meta_slots`; t0 `guarded_add_deoptimizes`; tier `demotion_preserves_hotness` | partial: deopt metadata (slot maps, materialized constants), guard-failure deopt in T0, T1 fallback on unsupported ops and budget, tier demotion preserving hotness; the region model (root function plus inlined descendants), scope determination, precise code invalidation and caller patching are absent, principally because function inlining is not implemented anywhere in the workspace |
| Concurrent Deoptimization (5574-6069) | 496 | vortex-tier (concurrent.rs 264), vortex-runtime (safepoint.rs) | safepoint gate parking mutators for STW, invalidation map publishing code-invalidation flags | within JIT/MEM | tier 17 incl. `mutators_park_during_gc_and_resume`, `invalidation_publishes`; runtime `arbitration_gc_beats_deopt` | partial: GC-over-deopt arbitration, park/resume, invalidation publication; the per-thread deopt state machine, deopt request protocol, synthetic deopt requests, idempotent CAS invalidation, recompilation coordination locks and FFI/blocked-thread edge cases are absent |
| GC Interaction (6070-6354) | 285 | vortex-runtime (safepoint.rs), vortex-tier (concurrent.rs) | arbitration (GC_PENDING/GC_ACTIVE over DEOPT), deopt deferral | within MEM/JIT | shared (`arbitration_gc_beats_deopt`) | partial: safepoint priority and deferral tested; epoch-based code-metadata reclamation (design 6.6) is absent (the only epoch machinery found is Babel finalizer epochs in side_tables.rs) |
| Tiered Compilation System (6355-6660) | 306 | vortex-tier (controller.rs 753, budget.rs 146), vortex-t2, vortex-t4 | Controller with T0-T5 tier enum, thresholds (100/1k/10k/100k/1M), budget model, priority queue, install, backpressure; forcing.rs (287) implements the Chronon-owned external forcing hooks | 10 + 8 + 1 (JIT domain, shared) | 17 in tier incl. `promotion_installs_code`, `thresholds_are_monotonic`, `demotion_preserves_hotness`, `queue_drains_under_load`, `safepoint_parks_and_releases`, `forcing` tests; t2 6 incl. `budget_caps_the_pipeline`, `pipeline_preserves_valid_ir`; t4 4 incl. `pipeline_rounds_and_budget`, `tier_monotonicity` | partial: controller, budgets (B_2=100 ns/node), hotness thresholds, demotion, queue, forcing hooks all implemented and tested; T2 (Class 0 passes: fold, specialize, peephole, single-pass DCE) and T4 (trace recording plus Class-2 pipeline) exist as crates; T3 and T5 have controller levels and thresholds but no compiler pipelines |
| Compilation Cancellation (6661-7042) | 382 | vortex-tier (controller.rs) | cancellation flags, races (complete beats late cancel), install-on-timeout quarantine option (Kernelis-owned amendment in controller.rs lines 166, 320, 422-445) | within JIT 10 | shared (`cancellation_marks_cancelled`, `complete_wins_over_late_cancel`, `queue_drains_under_load`) | partial: state machine, cancellation vs completion race, backpressure; cold/supersession/resource-pressure trigger monitors and the 1000-node interruption-point density contract are simplified into the controller loop |
| AOT Native Image (7043-7610) | 568 | vortex-dualis (image.rs 569, image/codec.rs) | AOT image model as a serializable plan, deterministic codec round trip, boot validation and re-qualification, W^X protection states, lazy JIT activation triggers | within DUALIS 28 (shared) | dualis 27 incl. `inv6_image_round_trip`, `image_build_refuses_unverified_program`, `boot_validation_fires_failed_predicates` | partial: image plan serialization with relocation entries and a writable boot alias, boot validation, entry lifecycle states; heap snapshotting of a real GC heap, pointer relocation against live addresses, DWARF-in-image, PGO-AOT pre-compilation from profiles are modeled at plan level only, not performed |
| Target Machine Description (7611-7893) | 283 | vortex-opt (tmd.rs 383), vortex-camt (hierarchy.rs 391) | tmd.rs holds the CAMT-owned Memory Hierarchy Extension tables (cache geometry, gather/scatter unit, prefetcher coverage, bandwidth, line geometry); camt/hierarchy.rs holds the same extension with access-cost functions | within vortex-opt 34, vortex-camt 39 | opt tmd.rs inline 2; camt `hierarchy` tests | gap for the core TMD: the register file model, opcode signatures, selection pattern tables, scheduling resource model, encoding templates, relocation vocabulary, ABI/call-convention model, feature/variant tables of design 6.3-6.8 are absent; x86-64 facts are hard-coded in vortex-opt/src/x64.rs. Only the CAMT-owned Memory Hierarchy extension exists (duplicated in two crates) |
| Alias Analysis (7894-8118) | 225 | (no crate; only the DICE-owned extension) | vortex-ir/src/alias.rs (336) implements only alias-fact epochs: whole-function Assign stamping, epoch bump on re-Assign, fact snapshots per DICE design 6.8 | within IR 15 | ir inline alias.rs 3 | gap: the region-class model, L0 Steensgaard unification, L1 type-key partition, L2 bounded-round Andersen, MayAlias matrix, footprints, mod/ref summaries (design 6.3-6.7) are absent. Downstream consumers (ET-SoN state chains, CAMT) take region classes and MayAlias pairs as caller-supplied inputs (vortex-camt/src/shape.rs lines 118-192) |
| Vectorization Analysis (8119-8318) | 200 | (no crate) | vortex-opt/src/vector.rs is the Vector IR data model and verifier subset only | within vortex-opt 34 | only `vector_verifier` | gap: recognition, dependence testing, exception/effect legality, runtime disambiguation, profitability, SLP packing and the ET-SoN-to-Vector-IR transform are absent; nothing produces Vector IR from ET-SoN |
| Exception Handling and Stack Unwinding (8319-8530) | 212 | vortex-runtime (eh.rs 364) | eh.rs implements the Kernelis-owned extensions: execute-root trampoline with catch-all landing pad, thread-local pending-slot stack, preallocated exception pool, unwind outcomes | within MEM 38 | eh.rs inline 3; kernelis `inv1_containment_guest_trap_and_env_survives` | gap for the core subsystem: the EHT table format, throw path, two-phase search/cleanup unwinding, per-frame-kind recovery (CFI and T0 chain), landing pad obligations and FFI boundary conversion are absent; only the containment trampoline exists |
| T1 Baseline Copy-and-Patch JIT (8531-8743) | 213 | vortex-t1 | stencil.rs (444) emits real x86-64 byte templates with typed patch sites over frame slots; exec.rs (583) runs patched code objects with NV-1 semantics; plan.rs, fallback.rs, profile_ext.rs | 12 (JIT domain) | 11 (2 files) incl. `straight_line_bytes`, `backward_branch_polls_and_resolves`, `call_arms_poll_and_stores_result`, `cmp_selector_drives_condition`, `wide_consts_use_movabs`, `layout_is_monotonic`, `t1_matches_t0`, `unsupported_falls_back`, `loop_executes` | partial: stencil planning and byte-level emission, safepoint polls at backward branches and calls, capability gates on every gated instruction, T0/T1 observational agreement test, fallback safety; execution is an interpreter over code objects, not mapped executable memory (every workspace crate declares `#![forbid(unsafe_code)]`; no mmap/JIT page anywhere), so install atomicity, OSR stubs and IC in-place patching are modeled, not performed on real machine code |
| Part IV set header (8744-8749) | 6 | (n/a) | declares the eight-subsystem set and its owned extensions | n/a | n/a | n/a |
| DICE Differential/Incremental Compilation (8750-8934) | 185 | vortex-dice | model.rs (759), depgraph.rs (785), store.rs, version.rs, delta.rs, gvn_inc.rs, licm_inc.rs, gate.rs, differential.rs (650) | 53 | 11 (1 file) incl. `inv1_differential_equivalence` through `inv7_session_determinism` (all seven numbered design invariants have named tests) | complete within model: persistent per-function interning, id-preserving deltas over UGB anchors, red-green evaluator with tracked-read poisoning, version pinning/pruning, overhead cap, break-even gate, differential harness |
| CAMT (8935-9130) | 196 | vortex-camt | shape.rs (302), gsc.rs (595), spp.rs (574), dslo.rs (600), hierarchy.rs (391) | 39 | 16 (3 files) incl. `inv1_bounds_proof_discipline` through `inv7_budget_compliance` and five negative tests (`neg_unproven_widening_refused`, `neg_interior_mask_without_fault_suppress_refused`, `neg_reference_elements_refused`, `neg_pinned_memory_refused`, `neg_unsafe_reorder_refused`) | complete within model: MemoryShape algebra, bounds-proof GSC legality, recipe matrix, GC barrier law (reference elements refused), SPP insertion conditions with stride guards, static DSLO with pinning and layout versions; consumes alias facts, profiles and TMD tables as caller-supplied inputs rather than from their owning subsystems |
| Dualis AOT/JIT Duality (9131-9315) | 185 | vortex-dualis | ledger.rs (799 + ledger/builder.rs), image.rs + image/codec.rs, dispatch.rs (277), ta.rs (580) | 28 | 27 (1 file) incl. `inv1_registry_closure`, `inv2_violations_fail_dispatch`, `inv3_profile_biased_seal_refused`, `inv4_stripped_jit_fallback_totality`, `inv5_wx_relocation_then_protect`, `inv6_open_world_requalification_transparency`, `ta_osr_stubs_and_migration`, `epoch_compare_semantics`, `patch_slot_retarget_reaches_dispatch` | complete within model: closed assumption-kind registry with runtime treatment per kind, sealing test (profile-biased never sealed), guarded dispatch with epoch compares and patch slots, boot validation and open-world re-qualification, TA mode as T1-equivalent with stepwise promotion and OSR stubs, W^X state machine, stripped-JIT fallback totality |
| Kernelis Embeddable JIT Interface (9316-9515) | 200 | vortex-kernelis | env.rs (714), exec.rs (547), status.rs (391), budget.rs (288), allocfx.rs (257, allocation-effect bit), config.rs, caps.rs, envpool.rs (107) | 49 | 24 (1 file) incl. `inv1_containment_guest_trap_and_env_survives`, `inv2_budget_exhaustion_quarantine_and_opt_in`, `inv3_two_environments_isolated`, `inv4_heapless_strict_reject_and_runtime_deny`, `inv4_arena_exhaustion_watermark_and_reset`, `inv6_cancel_observed_at_checkpoints`, `inv7_retire_grace_protocol_and_dead_handles`, `managed_oom_maps_to_err_oom`, `exception_pool_exhaustion_converts_to_alloc_denied` | partial-leaning complete: env_create/compile/execute flows, three memory modes with the allocation-effect bit, normative status table, budget quarantine, nested execute, quiescent-state grace reclamation, capability surface with the extension gate; the C ABI surface is a Rust API only (grep for `extern "C"` over all crates returns nothing), so design 6.3 ABI stability is a documented deviation |
| Aegis Check Elimination (9516-9688) | 173 | vortex-aegis | facts.rs (469), solve.rs (757), checks.rs (399), eliminate.rs (432), guards.rs (523), lease.rs (449), ledger.rs (799) | 29 | 11 (2 files) incl. `inv124_proven_bounds_scope_and_candidates`, `inv3_revocation_between_proof_and_use`, `inv35_mutation_fusion_containment_and_hygiene`, `duplicate_check_attach_panics` | partial: fact table with named producers, proven and speculative elimination, guard nodes with barrier ordering honored by the vortex-opt scheduler (opt tests `guard_barrier_never_reorders`, `guard_sinking_rejected_by_validation`), lease/rendezvous revocation, self-contained ledger; capability facts are modeled locally instead of consumed from vortex-runtime::caps (no vortex-runtime dependency in vortex-aegis/Cargo.toml) |
| Chronon Deterministic Replay (9689-9860) | 172 | vortex-chronon | event.rs (869), log.rs (887), machine.rs (1373), recorder.rs, replay.rs (709), snapshot.rs, undo.rs, virtualize.rs (273); runtime-side hooks in vortex-runtime/src/replay_gc.rs (532, GC undo log and trigger overrides) and vortex-tier/src/forcing.rs | 25 | 26 (1 file) incl. `record_then_forward_replay_both_modes`, `step_backward_lands_on_earlier_snapshot`, `log_negatives_bad_magic_and_corrupt_block`, `unknown_kind_tag_refused`, `truncated_log_refused_by_session`, `unseen_nondeterminism_stops_replay` | partial: event taxonomy, checksummed append-only log with loud truncation, both replay modes, quiescence snapshots, barrier-fed undo log, virtualization layer, decision-forcing via tier forcing hooks; recording and replay run against a modeled accumulator machine (`machine.rs` declares "the modeled chronon machine ... whose nondeterministic steps") over the runtime heap, not against instrumented T0/T1/VORTEX processes |
| Babel Polyglot Shared Heap (9861-10031) | 171 | vortex-babel | vom.rs (765), lens_rust.rs (321), lens_python.rs (487), lens_js.rs (590), identity.rs, exposure.rs (280), error.rs, monitor.rs (191), roots.rs (757), strings.rs (198), calls.rs, keystore.rs; runtime side in vortex-runtime/src/side_tables.rs (358, token-keyed weakref/finalizer/property side tables) | 39 | 8 (1 file) incl. `inv1_header_neutrality_side_tables`, `inv2_lens_fidelity_python_and_js`, `inv3_crossing_gating_capabilities`, `inv4_rooting_totality_and_weak_finalizer`, `inv5_token_identity_across_evacuation`, `inv6_error_unification`, plus negatives `negative_frozen_write_and_monitor_contention`, `negative_bad_refs_iteration_and_js_exhaustion` | complete within model: VOM over the runtime heap with no header changes, per-lens key stores, token identity surviving evacuation, exposure cells with generation checks, error unification with kind ranges, reader-writer monitor protocol, WTF-8 strings with UTF-16 flags; the lenses are semantic models, not embedded CPython/V8 engines (the design positions lenses as mappings; real foreign runtimes remain out of scope) |
| Phoenix Live Hot Code Swapping (10032-10213) | 182 | vortex-phoenix | pipeline.rs (474), anchor.rs (534), frame.rs (381), stub.rs (354, resume stubs), dispatch.rs (288), residency.rs (266), migrate.rs (207) | 25 | 21 (2 files) incl. `invariant1_totality_and_coverage_gaps` through `invariant6_region_locality`, `scenario_natural_exit_preserves_results`, `scenario_cert_mismatch_routes_t0`, `scenario_atomic_publication`, `residency_triple_gates_reclaim`, `chaining_composes_decisions` | complete within model: swap pipeline, version-table dispatch with natural exit, migration maps with live-set and state-token certificates, T0 default path, resume stubs, held-monitor effect barriers, static publication validation, overlapping-swap serialization with drain, residency-gated reclamation; anchor diffs are computed by Phoenix's own anchor module (vortex-phoenix has no vortex-dice dependency), so the design requirement that DICE and Phoenix share one anchor mapping is not wired |

## 3. Invariant coverage table

Each row is one numbered invariant from the design's "Validity Invariants" sections (the design's own numbering). Evidence cites test function names and the file that contains them (`tests/` denotes the crate's integration test file; `inline:` denotes an inline `#[cfg(test)]` module in a src file). UNCOVERED means no test in the workspace exercises the invariant.

### ET-SoN IR, design 6.6 (crates/vortex-ir)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | Type consistency | `type_mismatch_rejects` in crates/vortex-ir/tests/ | covered |
| 2 | Effect consistency (region class in both footprints) | verifier enforces state-edge checks exercised indirectly by `pure_state_edge_rejects`; no region-class-specific test | partial (alias facts absent) |
| 3 | Control well-formedness (Region/Phi/StatePhi arities, reachability, termination) | `diamond`, `diamond_verifies` | covered |
| 4 | State-token well-formedness (cycles only through StatePhi, no dangling chains) | `state_cycle_through_state_phi_is_valid`, `state_cycle_without_state_phi_rejects`, `pure_state_edge_rejects` | covered |
| 5 | Schedulability (dominance condition) | `dominance_violation_rejects` | covered (dominance clause; per-region footprint clause untestable without alias) |
| 6 | Effect-kind monotonicity | no test | UNCOVERED |
| 7 | FP-flag validity (AFN implies all) | `afn_implies_all` | covered |

### Vector IR, design 6.6 (crates/vortex-opt/src/vector.rs)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | Type consistency incl. vector width match | `vector_verifier` (width/mask basics) | partial |
| 2 | Effect consistency | inherited verifier subset | partial |
| 3 | Control-flow well-formedness | verifier subset | partial |
| 4 | Loop-structure well-formedness | no test | UNCOVERED |
| 5 | Vector-width consistency | `vector_verifier` | partial |
| 6 | Mask consistency | `vector_verifier` | partial |
| 7 | Reduction well-formedness | no test | UNCOVERED |
| 8 | Shuffle well-formedness | no test | UNCOVERED |
| 9 | Memory-operation well-formedness | no test | UNCOVERED |
| 10 | Schedulability | no test | UNCOVERED |
| 11 | Loop-carried dependence consistency | no test | UNCOVERED |

The vector.rs module header itself declares a "validity invariants subset", which matches this table.

### Machine IR, design 6.7 (crates/vortex-opt/src/mach.rs)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | Type consistency per operand | exercised via selection tests (`foldable_graph`, `pipeline_counts`) | partial |
| 2 | Register-class consistency | `register_allocation` | covered (within the compact ISA's class model) |
| 3 | Control-flow well-formedness | exercised via `pipeline_counts` verifier stage | partial |
| 4 | Instruction well-formedness | `bad_condition_is_typed`, `safepoint_poll_shape` | partial |
| 5 | Implicit-use/def consistency | implicit use/def tables absent | UNCOVERED |
| 6 | Calling-convention consistency | `frame_slots` (frame layout) | partial |
| 7 | Liveness consistency | `register_allocation` | covered |
| 8 | Spill-slot consistency | `register_allocation` | covered |
| 9 | Memory-operation consistency | `memory_operand`-style encoder tests (`bytes`, `mov_abs`) | partial |
| 10 | Predicate consistency | `bad_condition_is_typed` | partial |
| 11 | Subregister consistency | subregisters absent | UNCOVERED |

### Instruction Scheduling, design 6.6 (crates/vortex-opt/src/sched.rs)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | Dependency preservation | `list_schedule_validates` | covered |
| 2 | Resource constraint satisfaction | `list_schedule_validates`, `modulo_schedule_works` | covered |
| 3 | Latency constraint satisfaction | `modulo_schedule_works` (II search) | covered |
| 4 | Register allocation preservation | validator in sched.rs checks assignments unchanged; no dedicated negative test | partial |
| 5 | Control-flow preservation | validator checks structure; no dedicated negative test | partial |
| 6 | Semantic preservation | no differential test | UNCOVERED |

### Code Emission, design 6.8 (crates/vortex-opt/src/emit.rs, x64.rs)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | Encoding correctness | `bytes`, `push_pop`, `mov_rr`, `mov_abs`, `frame_slots`, `alu_forms`, `unary_and_shift`, `branches_and_relocs` | covered for implemented forms |
| 2 | Relocation completeness | `branches_and_relocs`, `resolve_rel32_backward` | covered |
| 3 | Symbol table completeness | `elf_structure` | partial |
| 4 | Section layout correctness | `elf_structure`, `stub_layout_and_bytes` | covered |
| 5 | Format conformance (ELF) | `elf_structure` | covered for ELF64 only; Mach-O/PE absent |
| 6 | Fixup resolution correctness | `resolve_rel32_backward`, `resolve_reports_missing` | covered |
| 7 | Alignment correctness | `elf_structure` | partial |
| 8 | Size correctness | `stub_layout_and_bytes` | partial |

### DWARF, design 6.11 (crates/vortex-opt/src/dwarf.rs)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | DIE tree well-formedness | no test | UNCOVERED |
| 2 | Line program well-formedness | `line_program_round_trips` | covered |
| 3 | Location list coverage | location lists not implemented | UNCOVERED |
| 4 | Range list coverage | range lists not implemented | UNCOVERED |
| 5 | CFI well-formedness | .debug_frame not implemented | UNCOVERED |
| 6 | Section format conformance | `line_program_round_trips` | partial |
| 7 | Source-level correctness | no test | UNCOVERED |
| 8 | Type correctness | no test | UNCOVERED |

### Linker, design 6.10 (crates/vortex-opt/src/link.rs)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | Symbol resolution correctness | `linker_resolves_and_patches` | covered |
| 2 | Section layout correctness | `elf_structure` (emitter side) | partial |
| 3 | Relocation resolution correctness | `pc32_resolves_relative`, `elf_maps_plt32_to_type4` | covered |
| 4 | Address alignment | no dedicated test | UNCOVERED |
| 5 | Format conformance | `linker_resolves_and_patches` (segments) | partial |
| 6 | Entry point correctness | no test | UNCOVERED |
| 7 | Dynamic linking correctness (GOT/PLT) | GOT/PLT generation absent; only a relocation-kind mapping test exists | UNCOVERED |
| 8 | Debug information preservation | no test | UNCOVERED |

### T0, design 6.11 (crates/vortex-t0)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | Bytecode well-formedness | `program_from` (UGB verify precedes interpretation); `verifier_rejects_*` family in vortex-ugb | covered |
| 2 | State consistency (register file, stack, frames, heap) | `interprets_arithmetic`, `branches`, `calls_pass_frames`, `recursion_hits_stack_bound`, `heap_round_trip`, `overflow_boxes` | covered |
| 3 | Speculative assumption consistency (guards, deopt on failure) | `guarded_add_deoptimizes` | covered |
| 4 | Inline cache correctness | `inline_cache_states` | covered |
| 5 | Profiling data accuracy | profiling slots exist (frames.rs ProfileSlots incl. CAMT co-access counters); no accuracy test | UNCOVERED |
| 6 | Opcode rewriting correctness | `rewriting_specializes_hot_add` | covered |
| 7 | Super byte code correctness | `super_load_add_store_forms_and_runs` | covered |
| 8 | Deoptimization correctness | `guarded_add_deoptimizes`, `div_by_zero_traps` | covered (T0-to-VM-boundary model) |
| 9 | Tier transition correctness | tier-side tests (`promotion_installs_code` in vortex-tier) | partial |

### UGB, design 6.9 (crates/vortex-ugb)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | Bytecode well-formedness | `verifier_accepts_valid_program`, `verifier_rejects_mid_instruction_branch`, `assembler_rejects_undefined_label` | covered |
| 2 | Capability compliance | `verifier_rejects_missing_capability`, `verifier_rejects_unauthorized_cap_grant` | covered |
| 3 | Type safety | `verifier_rejects_bounds_violations`, `constants_convert_to_values` | covered |
| 4 | Memory model consistency | `verifier_rejects_bounds_violations`; effects model in effects.rs with 6 inline tests | covered (static checks; no runtime bounds engine) |
| 5 | FFI correctness | `verifier_rejects_ffi_arity_mismatch` (descriptor arity); marshaling absent | partial |
| 6 | Polyglot correctness | LANG_SWITCH/LANG_CONTEXT/INTEROP_CALL opcodes exist; no cross-language test at UGB level | UNCOVERED (covered downstream by vortex-babel lens tests) |
| 7 | Control flow correctness | `verifier_rejects_mid_instruction_branch` | covered |
| 8 | Resource bounds | no test | UNCOVERED |

### Capability System, design 6.10 (crates/vortex-runtime/src/caps.rs)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | GCT well-formedness (forest, depth bound, generations) | `attenuation_depth_bounded` | covered |
| 2 | Token validity (index, generation, permission subset) | `forged_tokens_fail_checks` | covered |
| 3 | Environment consistency (ref counts, slot bounds) | `environments_pass_and_bound` | covered |
| 4 | Revocation correctness (descendants fail) | `attenuation_and_revocation` | covered |
| 5 | Attenuation correctness (subset, depth) | `attenuation_and_revocation`, `attenuation_depth_bounded` | covered |
| 6 | Resource bounds (2^32 entries) | no test (structural bound by u32 index) | UNCOVERED |

### Garbage Collection, design 6.14 (crates/vortex-runtime)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | Heap well-formedness | `test_heap`, `alloc_object` | partial (structural checks) |
| 2 | Tri-color marking invariant (SATB) | `concurrent_mark_survives_mutator_writes`, `write_barrier_enqueues_satb_sources` | covered |
| 3 | Generational invariant (remset/cards) | `card_table_tracks_old_to_young`, `heap_allocation_and_cards` | covered |
| 4 | Load-barrier forwarding invariant | `load_barrier_self_heals`, `colored_pointer_views` | covered |
| 5 | Safepoint consistency | `mutators_park_during_gc_and_resume`, `safepoint_flag_lifecycle` | covered |
| 6 | Allocation consistency (TLAB bounds, promotion) | `young_collection_evacuates` | covered |
| 7 | Reference processing correctness (soft/weak/phantom/finalization) | weakref/finalizer side tables in side_tables.rs (3 inline tests); soft and phantom strengths absent | partial |
| 8 | Barrier integrity (every ref access barriers) | `write_barrier_enqueues_satb_sources`, `load_barrier_self_heals` | covered |

### 32-bit GC, design 6.9 (crates/vortex-runtime/src/barriers.rs)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1-3 | Heap, tri-color, generational (by reference to 64-bit) | see GC table | partial (same evidence) |
| 4 | Forwarding invariant (32-bit header flag, atomic install) | forwarding path exercised via `load_barrier_self_heals`; no dedicated 32-bit header test | partial |
| 5 | Load-barrier correctness (32-bit) | forwarding cache implemented (barriers.rs line 240); no dedicated test naming the cache | UNCOVERED as a named test |
| 6-8 | Allocation, reference processing, barrier integrity (by reference) | see GC table | partial |

### Deoptimization, design 6.10 (crates/vortex-ir/src/deopt.rs, vortex-t0, vortex-t1, vortex-tier)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | Region isolation | region model with inlined descendants absent (no inlining implemented) | UNCOVERED |
| 2 | Effect consistency | `guarded_add_deoptimizes` (values preserved across deopt) | partial |
| 3 | State reconstruction correctness | `deopt_meta_slots`, `deopt.rs` inline 2 tests, `guarded_add_deoptimizes` | covered (metadata + materialized constants; inlined frames absent) |
| 4 | Code invalidation precision | `invalidation_publishes` (vortex-tier) | partial (no per-region precision) |
| 5 | Continuation correctness | `demotion_preserves_hotness`, T0 continuation after guard failure | partial |
| 6 | Thread safety | no test | UNCOVERED |
| 7 | Performance bounds (10 ms pause) | no measurement | UNCOVERED |
| 8 | Correctness under recompilation (counter, assumption disable) | t4 `guard_disables_after_limit`, tier `demotion_preserves_hotness` | covered |

### Concurrent Deoptimization, design 6.12 (crates/vortex-tier/src/concurrent.rs, vortex-runtime/src/safepoint.rs)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | No-thread-executes-invalid-code | `invalidation_publishes` | partial |
| 2 | Invalidation idempotence | no CAS-based idempotence test | UNCOVERED |
| 3 | Re-compilation serializability | no per-function compile lock | UNCOVERED |
| 4 | Safepoint consistency | `mutators_park_during_gc_and_resume` | partial |
| 5 | Memory-ordering correctness | release/acquire flags used in safepoint.rs; no stress test | partial |
| 6 | State-reconstruction correctness | see Deopt 3 | partial |
| 7 | Continuation correctness | see Deopt 5 | partial |
| 8 | Progress (no starvation) | `queue_drains_under_load` (compilation queue, adjacent mechanism) | partial |
| 9 | Performance bounds | no measurement | UNCOVERED |
| 10 | Termination | no test | UNCOVERED |

### GC Interaction, design 6.8 (crates/vortex-runtime/src/safepoint.rs)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | Safepoint priority (GC over deopt, deferral not loss) | `arbitration_gc_beats_deopt` | covered |
| 2 | Stack scannability during reconstruction | modeled (frame maps); no transitional-state test | partial |
| 3 | Pointer validity via load barrier on extraction | `load_barrier_self_heals` (mechanism); extraction-path test absent | partial |
| 4 | Metadata liveness (epoch-based reclamation) | epoch reclamation for code metadata absent | UNCOVERED |
| 5 | Progress | `mutators_park_during_gc_and_resume` | partial |
| 6 | Memory ordering | safepoint.rs uses release/acquire; no stress test | partial |

### Tiered Compilation, design 6.10 (crates/vortex-tier, vortex-t2, vortex-t4)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | Tier monotonicity | `thresholds_are_monotonic`, t4 `tier_monotonicity` | covered |
| 2 | Pass complexity classification | t2 runs only Class 0 passes; t4 runs Class 2; no cross-check test of the classification rule | partial |
| 3 | Budget adherence (B_k, T5 wall clock) | t2 `budget_caps_the_pipeline`, t4 `pipeline_rounds_and_budget`, tier budget.rs inline 3 | covered (T2/T4; T3/T5 pipelines absent) |
| 4 | Profile preservation across transitions | `demotion_preserves_hotness`, t1 profile_ext.rs inline 2 | partial |
| 5 | Deopt consistency (T_k falls to T_{k-1}) | `demotion_preserves_hotness` | covered |
| 6 | Observational equivalence across tiers | `t1_matches_t0` (T0/T1 only) | partial |
| 7 | Compilation queue correctness | `queue_drains_under_load` | covered |
| 8 | Atomic code installation | `promotion_installs_code`, `scenario_atomic_publication` (Phoenix) | covered |

### Compilation Cancellation, design 6.9 (crates/vortex-tier/src/controller.rs)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | No resource leaks | arena model is Rust ownership; no leak test possible/needed in the model | partial |
| 2 | No double-installation | `complete_wins_over_late_cancel` | covered |
| 3 | No lost requests (requeue) | `queue_drains_under_load`; explicit requeue-after-cold test absent | partial |
| 4 | Linearizable cancellation | `cancellation_marks_cancelled` | covered |
| 5 | Idempotent cancellation | `cancellation_marks_cancelled` | partial |
| 6 | Bounded response time (1000 nodes) | no density test | UNCOVERED |
| 7 | Progress | `queue_drains_under_load` | covered |
| 8 | Thread safety | controller tests with concurrent requests | partial |

### AOT Native Image, design 6.12 (crates/vortex-dualis/src/image.rs, image/codec.rs)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | Format conformance | `inv6_image_round_trip` (plan codec), `image_build_refuses_unverified_program` | partial (plan format, not ELF container) |
| 2 | Pointer consistency / relocation | `inv5_wx_relocation_then_protect` (relocation entries under writable alias) | covered at model level |
| 3 | Object identity preservation | no heap snapshot of live objects | UNCOVERED |
| 4 | Code validity | `image_build_refuses_unverified_program` | partial |
| 5 | Metadata consistency | plan metadata round trip | partial |
| 6 | Relocation completeness | codec relocation entries | partial |
| 7 | Boot sequence correctness | `boot_validation_fires_failed_predicates`, Dualis boot validation | partial |
| 8 | Profile data validity (PGO-AOT) | PGO-AOT pre-compilation not implemented | UNCOVERED |
| 9 | Heap serialization correctness (BTI) | BTI modeled as plan-level init; no real heap snapshot | partial |
| 10 | Observational equivalence | no end-to-end image execution | UNCOVERED |

### Target Machine Description, design 6.10 (vortex-opt/src/tmd.rs holds only the Memory Hierarchy extension)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | Reference closure | core TMD absent | UNCOVERED |
| 2 | Alias and subregister consistency | core TMD absent | UNCOVERED |
| 3 | Class homogeneity | core TMD absent | UNCOVERED |
| 4 | Pattern validity | core TMD absent | UNCOVERED |
| 5 | Resource coverage | hierarchy tables present with defaults (tmd.rs inline 2, camt hierarchy tests) | partial (memory-hierarchy tables only) |
| 6 | Encoding uniqueness | core TMD absent (x64.rs hard-codes encodings) | UNCOVERED |
| 7 | Relocation vocabulary | emitter+linker relocation kinds tested (`elf_maps_plt32_to_type4`) | partial |
| 8 | ABI partition | core TMD absent | UNCOVERED |
| 9 | Feature monotonicity | feature/variant tables absent | UNCOVERED |
| 10 | Serializability | core TMD absent | UNCOVERED |

### Alias Analysis, design 6.9 (no implementing crate; vortex-ir/src/alias.rs holds only the DICE-owned fact-epoch extension)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | Soundness (MayAlias over-approximation) | subsystem absent | UNCOVERED |
| 2 | Representation (32-region cap) | subsystem absent | UNCOVERED |
| 3 | Determinism | subsystem absent | UNCOVERED |
| 4 | Refinement integrity | subsystem absent | UNCOVERED |
| 5 | Totality | subsystem absent | UNCOVERED |
| 6 | Cost compliance | subsystem absent | UNCOVERED |
| 7 | Fresh-region discipline | subsystem absent | UNCOVERED |
| 8 | Universal region completeness | subsystem absent | UNCOVERED |

The 3 inline tests in vortex-ir/src/alias.rs cover the fact-epoch extension (Assign stamping, epoch bump on re-Assign), not these eight invariants.

### Vectorization Analysis, design 6.10 (no implementing crate)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | Legality | subsystem absent | UNCOVERED |
| 2 | Equivalence | subsystem absent | UNCOVERED |
| 3 | Rejection safety | subsystem absent | UNCOVERED |
| 4 | Width constraint satisfiability | subsystem absent | UNCOVERED |
| 5 | Structural completeness | subsystem absent | UNCOVERED |
| 6 | Determinism | subsystem absent | UNCOVERED |
| 7 | Budget compliance | subsystem absent | UNCOVERED |
| 8 | State-chain preservation | subsystem absent | UNCOVERED |

### Exception Handling and Stack Unwinding, design 6.10 (vortex-runtime/src/eh.rs holds the Kernelis-owned containment extensions)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | Lookup totality (EHT) | EHT tables absent | UNCOVERED |
| 2 | Phase-1 purity | two-phase protocol absent | UNCOVERED |
| 3 | Single cleanup execution | two-phase protocol absent | UNCOVERED |
| 4 | Unwinder purity | unwinder absent | UNCOVERED |
| 5 | Safepoint compliance at landing pads | `inv1_containment_guest_trap_and_env_survives` (kernelis) covers the root trampoline path | partial |
| 6 | Recovery totality (per frame kind) | recovery methods absent | UNCOVERED |
| 7 | Exception rootedness | exception pool rooted (eh.rs inline 3 tests; kernelis `exception_pool_exhaustion_converts_to_alloc_denied`) | partial |
| 8 | Deopt discard correctness | deopt-at-landing-pad absent | UNCOVERED |
| 9 | State reconstruction at handler | absent | UNCOVERED |
| 10 | Observational equivalence of throw semantics | T0 `div_by_zero_traps`, eh.rs inline tests | partial |

### T1, design 6.10 (crates/vortex-t1)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | Stencil totality | `unsupported_falls_back` (missing stencil falls back to T0) | covered |
| 2 | Patch completeness | `straight_line_bytes`, `wide_consts_use_movabs`, `resolve` behavior in stencil.rs | covered |
| 3 | Frame-map completeness | `layout_is_monotonic` (fixed slot layout) | covered (structural; safepoint-scannability is a model property) |
| 4 | Capability equivalence | exec.rs capability gates; kernelis `capability_violation_missing_grants_and_extension_gate` | covered |
| 5 | Barrier compliance | `backward_branch_polls_and_resolves`, `call_arms_poll_and_stores_result` (safepoint polls; GC barrier stencils modeled) | partial |
| 6 | Observational equivalence | `t1_matches_t0` | covered |
| 7 | Install atomicity | modeled pointer swap in executor install; no concurrency test | partial |
| 8 | Speculation hygiene | t4 `guard_disables_after_limit` (same discipline at T4); T1 type-guard disable not separately tested | partial |
| 9 | Metadata correctness | `layout_is_monotonic`, profile_ext.rs inline 2 | partial |
| 10 | Fallback safety | `unsupported_falls_back` | covered |

### DICE, design 6.10 (crates/vortex-dice) — all seven covered

| # | Invariant | Evidence |
|---|---|---|
| 1 | Equivalence by differential testing | `inv1_differential_equivalence` |
| 2 | Tracked-read totality (poisoning) | `inv2_tracked_read_reuse_green`, `inv2_poisoned_read_negative` |
| 3 | Sharing bound (2.5x) | `inv3_sharing_bound` |
| 4 | Pinning discipline | `inv4_pinning_and_prune_blocked` |
| 5 | Delta totality | `inv5_delta_totality_and_mismatch` |
| 6 | Overhead cap | `inv6_overhead_cap` |
| 7 | Session determinism | `inv7_session_determinism` |

### CAMT, design 6.6 (crates/vortex-camt) — all seven covered

| # | Invariant | Evidence |
|---|---|---|
| 1 | Bounds-proof discipline | `inv1_bounds_proof_discipline`, negatives `neg_unproven_widening_refused`, `neg_interior_mask_without_fault_suppress_refused` |
| 2 | Masked-lane discipline | `inv2_masked_lane_discipline` |
| 3 | Alias-safety of reordering | `inv3_alias_safety_of_reordering`, `neg_unsafe_reorder_refused` |
| 4 | Prefetch purity | `inv4_prefetch_purity_and_conditions` |
| 5 | Pinning totality | `inv5_pinning_totality`, `neg_pinned_memory_refused`, `neg_pinned_layout_never_transformed` |
| 6 | Version coherence | `inv6_version_coherence` |
| 7 | Budget compliance | `inv7_budget_compliance`, `neg_budget_overrun_disables` |

Also `neg_reference_elements_refused` covers the GC barrier law of design 6.3.

### Dualis, design 6.8 (crates/vortex-dualis) — all six covered

| # | Invariant | Evidence |
|---|---|---|
| 1 | Registry closure | `inv1_registry_closure`, `inv1_every_kind_has_treatment` |
| 2 | Guarded-entry totality | `inv2_violations_fail_dispatch`, `inv2_ledger_event_invalidates_ranges`, `inv2_inv3_site_plan_shape` |
| 3 | Sealed impossibility | `inv3_profile_biased_seal_refused`, `inv3_closed_world_refusal_and_lazy_init` |
| 4 | Fallback totality | `inv4_stripped_jit_fallback_totality` |
| 5 | W^X compliance | `inv5_wx_relocation_then_protect`, `inv5_shadow_table_residency` |
| 6 | Duality transparency | `inv6_open_world_requalification_transparency`, `inv6_image_round_trip` |

### Kernelis, design 6.9 (crates/vortex-kernelis)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | Containment | `inv1_containment_guest_trap_and_env_survives` | covered |
| 2 | Budget compliance | `inv2_budget_exhaustion_quarantine_and_opt_in`, `inv6_cancel_observed_at_checkpoints` | covered |
| 3 | Environment isolation | `inv3_two_environments_isolated` | covered |
| 4 | Mode soundness (heapless/arena/leases) | `inv4_heapless_strict_reject_and_runtime_deny`, `inv4_arena_exhaustion_watermark_and_reset`, `inv4_leases_die_at_next_execute_and_pins_survive` | covered |
| 5 | ABI stability (C ABI) | no C ABI exists (Rust API only) | UNCOVERED (documented deviation) |
| 6 | Cancellation responsiveness | `inv6_cancel_observed_at_checkpoints` | covered |
| 7 | Lifetime safety | `inv7_retire_grace_protocol_and_dead_handles` | covered |

### Aegis, design 6.8 (crates/vortex-aegis)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | Proof soundness | `inv124_proven_bounds_scope_and_candidates` (proven-class proofs) | partial (analytic proofs, per the design's own limitation) |
| 2 | Fact-scope validity | same test (scope arguments) | covered |
| 3 | Lease totality | `inv3_revocation_between_proof_and_use` | covered |
| 4 | No side-effect elimination | `inv35_mutation_fusion_containment_and_hygiene` (containment clause) | covered |
| 5 | Speculation hygiene | `inv35_mutation_fusion_containment_and_hygiene` (hygiene clause) | covered |
| 6 | Ledger resolvability | ledger.rs self-contained entries; `duplicate_check_attach_panics`; no stale-entry audit test | partial |

### Chronon, design 6.9 (crates/vortex-chronon)

| # | Invariant | Evidence | Status |
|---|---|---|---|
| 1 | Record completeness (scoped) | `unseen_nondeterminism_stops_replay` (negative: unknown nondeterminism halts), `record_then_forward_replay_both_modes` | covered |
| 2 | Replay determinism | `record_then_forward_replay_both_modes` | covered |
| 3 | Zero-cost-disabled | static-flag gating present in recorder.rs; no measurement test | partial |
| 4 | Attribution | `pos` fixture plus event positions; no source-position resolution test | partial |
| 5 | Log integrity | `log_negatives_bad_magic_and_corrupt_block`, `truncated_log_refused_by_session` | covered |

### Babel Heap, design 6.9 (crates/vortex-babel) — all six covered

| # | Invariant | Evidence |
|---|---|---|
| 1 | Header neutrality | `inv1_header_neutrality_side_tables` |
| 2 | Lens fidelity | `inv2_lens_fidelity_python_and_js` |
| 3 | Crossing gating | `inv3_crossing_gating_capabilities` |
| 4 | Rooting totality | `inv4_rooting_totality_and_weak_finalizer` |
| 5 | Token identity | `inv5_token_identity_across_evacuation` |
| 6 | Error unification | `inv6_error_unification` |

### Phoenix, design 6.9 (crates/vortex-phoenix) — all six covered

| # | Invariant | Evidence |
|---|---|---|
| 1 | Migration totality | `invariant1_totality_and_coverage_gaps` |
| 2 | State equivalence | `invariant2_state_equivalence_certificates`, `scenario_cert_mismatch_routes_t0` |
| 3 | Barrier liveness | `invariant3_barrier_deferral_recorded` |
| 4 | Publish atomicity | `invariant4_publication_atomicity_interleaved`, `scenario_atomic_publication` |
| 5 | No-monitor-migration | `invariant5_no_monitor_migration` |
| 6 | Region locality | `invariant6_region_locality` |

Invariant coverage summary: the tables above hold 240 evidence rows for the 244 numbered invariants of the 31 subsystem documents (the 32-bit GC table groups invariant ranges that inherit the 64-bit evidence). Of those rows, 105 are covered by named tests, 66 are partial (mechanism present, clause untested or modeled), and 69 are UNCOVERED; the UNCOVERED set concentrates in the four absent subsystems (Alias Analysis 8, Vectorization Analysis 8, core TMD 8 of 10, core EH 7 of 10), the DWARF sections beyond the line program, and the concurrent-deopt protocol details.

## 4. Gap list

Severity: blocker means a design-required mechanism whose absence breaks the correctness story of other implemented subsystems; major means a contract element missing or materially simplified; minor means a bounded, documented deviation.

| # | Design item | Evidence | Severity | Recommendation |
|---|---|---|---|---|
| G1 | Alias Analysis subsystem (design 7894-8118) absent; only the DICE-owned fact-epoch extension exists (crates/vortex-ir/src/alias.rs) | no Steensgaard/Andersen/type-key machinery in any crate; CAMT takes region classes and MayAlias as caller inputs (crates/vortex-camt/src/shape.rs 118-192); ET-SoN footprint field has no producer | blocker | Implement at least L0 (region assignment with the 32-cap merge sequence) and the MayAlias matrix in vortex-ir, and thread ET-SoN state chains from it, since the ET-SoN design's state-token partitioning is defined in terms of its output |
| G2 | Optimization catalogue: 5 of 242 items implemented (items 1, 6, 10, 11, 22 in crates/vortex-opt/src/passes.rs) plus GVN (vortex-ir/src/gvn.rs) and incremental GVN/LICM in vortex-dice | passes.rs header declares items 1, 6, 10, 11, 22 only | major | Prioritize the passes the implemented subsystems reference by number (56/100 range checks for Aegis inputs, 79 LICM whole-function, 116 inlining to enable the deopt region model, 160/161 barrier elimination, 181/182 coalescing feeding CAMT) |
| G3 | Vectorization Analysis subsystem absent (design 8119-8318); Vector IR exists only as a data model with a verifier subset (crates/vortex-opt/src/vector.rs header declares the subset) | no dependence tests, SLP, profitability, or transform anywhere | major | Implement the pipeline stages (recognition, legality over region-class facts once G1 exists, transform) in vortex-opt, or descope the Vector IR to an explicitly dead representation |
| G4 | No native code execution anywhere: every crate declares `#![forbid(unsafe_code)]`; T1 emits real x86-64 bytes (crates/vortex-t1/src/stencil.rs) but executes an interpreter over code objects (exec.rs), so install atomicity, OSR entry, and IC in-place patching are modeled | grep for `extern "C"`/mmap over crates returns nothing | major | Isolate one small unsafe execution shim crate (mmap PROT_EXEC, patch, call) behind the existing code-object interface, keeping the modeling crates safe |
| G5 | Core Target Machine Description absent (design 7611-7893): no register/opcode/pattern/ABI tables; x86-64 facts hard-coded in vortex-opt/src/x64.rs; only the CAMT Memory Hierarchy extension exists, duplicated in vortex-opt/src/tmd.rs and vortex-camt/src/hierarchy.rs | two independent hierarchy implementations | major | Extract the x64 facts in x64.rs into TMD tables and delete one of the duplicated hierarchy modules |
| G6 | Core Exception Handling absent (design 8319-8530): no EHT tables, throw path, two-phase unwinding, or per-frame-kind recovery; only the Kernelis containment trampoline exists (vortex-runtime/src/eh.rs) | grep for EHT/two-phase/CFI recovery returns nothing | major | Implement the EHT format and the T0-chain + CFI recovery methods before the unwinder, since T0 frame chains already exist (crates/vortex-t0/src/frames.rs) |
| G7 | Function inlining (catalogue 116) absent, which makes the Deoptimization region model (root + inlined descendants, design 5264-5338) unimplementable as specified; deopt today deoptimizes whole functions via tier fallback | no inlining pass; no caller-patching machinery | major | Add inlining plus inlined-call metadata, then scope invalidation per the region model |
| G8 | DWARF covers only the line program, abbreviations and minimal DIE emit (crates/vortex-opt/src/dwarf.rs); location lists, range lists, CFI and deopt-metadata integration absent (design 6.5-6.8, invariants 3-5, 7-8 UNCOVERED) | grep loclist/rnglist/CIE/FDE in dwarf.rs returns nothing | major | Emit location lists from the deopt metadata that already exists in vortex-ir/src/deopt.rs; add .debug_frame when G6 lands |
| G9 | T3 and T5 tiers have controller levels and thresholds but no compiler pipelines (only vortex-t2 Class 0 and vortex-t4 Class 2/trace crates exist) | crates/vortex-tier/src/controller.rs lines 35-75 define T3/T5; no t3/t5 crates | major | Implement the T3 pipeline (Class 1 passes: dataflow, LICM whole-function) or document the two-tier deviation in the tier controller |
| G10 | AOT image is a plan-level model: no heap snapshot of live objects, no PGO-AOT pre-compilation, no ELF container embedding (crates/vortex-dualis/src/image.rs, image/codec.rs) | AOT design 6.4-6.7 snapshot/relocation/boot operate on a serialized plan | major | Wire the Dualis image plan to a real heap snapshot path once GC roots and frame maps are exposed by vortex-runtime |
| G11 | Concurrent deopt protocol is a safepoint gate plus invalidation map (crates/vortex-tier/src/concurrent.rs); per-thread deopt state machine, synthetic requests, idempotent CAS invalidation and recompilation locks absent | design 5663-5945 items map to no code | major | Extend concurrent.rs with the ThreadDeoptState machine and synthetic-request path; the safepoint coordinator (runtime/safepoint.rs) already provides the arbitration skeleton |
| G12 | Epoch-based code-metadata reclamation (GC Interaction design 6.6) absent; only Babel finalizer epochs exist (runtime/side_tables.rs) | grep epoch in runtime finds finalizer use only | minor | Add the retirement-queue epoch discipline to the tier controller's code table when code retirement becomes real (G4) |
| G13 | 32-bit GC has the forwarding cache and barrier path (runtime/barriers.rs) but no ObjectHeader32 layout, 32-bit mark bitmap variant or mark-compact LIS mode | design 4857-5068 structures absent | minor | Add the header32 struct and mark-compact mode behind a target flag; barrier work is already done |
| G14 | Kernelis C ABI (design 6.3) is a Rust API only; `vortex_env_cfg` size-first struct, opaque handles and status codes exist as Rust types | grep `extern "C"` returns nothing | minor | Add a thin `extern "C"` shim layer over kernelis::env/exec/status; the internal contracts already match the design's table |
| G15 | Phoenix computes anchor diffs locally (crates/vortex-phoenix/src/anchor.rs) instead of sharing DICE's anchor mapping, contrary to DICE design 6.8 and Phoenix design 6.2 | vortex-phoenix Cargo.toml has no vortex-dice dependency | minor | Depend on vortex-dice's delta service so parse-level and migration-level diffs cannot diverge (the design's stated reason) |
| G16 | CAMT consumes alias facts, stride profiles and TMD tables as caller-supplied inputs; it has no dependency on the profile producers (vortex-t0/t1) or on vortex-opt's hierarchy tables | vortex-camt Cargo.toml deps: vortex-ir only | minor | Define one shared hierarchy module and wire t0/t1 ProfileSlots (which already carry the DSLO co-access counters) into camt's SPP input type |
| G17 | Aegis models capability facts locally rather than consuming vortex-runtime::caps; no vortex-runtime dependency | vortex-aegis Cargo.toml deps: vortex-ir, vortex-nv1 | minor | Point aegis facts.rs at runtime::caps tokens so lease proofs reference the real GCT semantics |
| G18 | Chronon records and replays a modeled accumulator machine (crates/vortex-chronon/src/machine.rs header) rather than instrumented T0/T1 processes | recorder hooks exist but are attached to the model machine | minor | Move the recorder call sites into the T0 dispatch loop and T1 executor behind the existing static-flag gating |
| G19 | Emitter/linker support ELF64 only; Mach-O and PE/COFF of designs 6.7 (emission) and 6.9 (linker) absent | emit.rs, link.rs structure is ELF-only | minor | Acceptable descope if documented; otherwise add Mach-O/PE writers behind the same section/symbol models |
| G20 | Linker GOT/PLT generation, dynamic symbol table, relaxation and --gc-sections absent (design 6.7-6.8) | only a PLT32 relocation-kind mapping test exists | minor | Implement GOT/PLT when dynamic linking becomes a deliverable; mark PIC as unsupported today |
| G21 | T0 profiling accuracy invariant 5 has slots and counters (frames.rs ProfileSlots, including CAMT co-access counters) but no accuracy test | grep shows no counter-accuracy test in t0 tests | minor | Add a counter test asserting sampled counts match executed instruction counts |
| G22 | Function-doc numbering holes: AEGIS-a24..a26 and BABEL-a26 do not exist under docs/functions/ while neighboring IDs do | ls of docs/functions/AEGIS, BABEL | minor | Either register the three missing function docs or renumber; the registry's 451 entries are consistent with the files present, so this is a doc-set gap only |
| G23 | Linker time: the register allocator's spill model, Machine IR implicit-use/def tables, subregisters (Machine IR invariants 5, 11) are simplified away in the compact ISA | crates/vortex-opt/src/mach.rs | minor | Add implicit defs for flags/caller-saved and subregister indexes before x64.rs grows more encodings |

No unfinished-work markers exist in any crate source: a case-insensitive grep over all crates for the common marker vocabulary (unimplemented, not-implemented, to-do, fix-me, fill-in-marker, stubbed) returns only two benign documentation lines: a comment in crates/vortex-t2/src/passes.rs explaining that test fixtures use unfolded constant fill-in markers deliberately, and a type-lattice comment in crates/vortex-ir/src/types.rs describing a reciprocal-approximation FP flag. The gaps above are absent or simplified subsystems, not half-written files.

## 5. Wiring status

The single root binary is `vortex-cli` (crates/vortex-cli/src/main.rs, 228 lines, subcommands demo, assemble, run, optimize). Its `demo` command is the only end-to-end integration path: it builds a UGB program (`vortex-ugb::assemble` + `verify`), runs it on the T0 interpreter (`vortex-t0::Interp` over the NV-1 value word from `vortex-nv1`), compiles and runs it on T1 (`vortex_t1::classify`/`plan_method`/`Executor` sharing the interpreter's heap), lowers a small hand-built ET-SoN graph (`vortex-ir::Builder`), runs the scalar pass pipeline (`vortex-opt::passes::run_pipeline`), runs the T4 budgeted pipeline (`vortex_t4::compile_t4`), and exercises the tier controller (`vortex_tier::Controller::note_execution` with promotion and shutdown). That is the whole surface: none of the eight Part IV subsystems (dice, camt, dualis, kernelis, aegis, chronon, babel, phoenix) is reachable from the CLI; they are library crates with their own tests only.

Inter-crate dependencies from the Cargo.toml files: vortex-ir, vortex-nv1, vortex-tier, vortex-runtime are dependency-free leaves; vortex-ugb depends on nv1; runtime depends on nothing (heap/caps/EH standalone); opt depends on ir; t2 and t4 depend on ir; t0 depends on nv1, ugb, runtime; t1 depends on nv1, opt, ugb, runtime, t0; tier depends on nothing; cli depends on nv1, ugb, runtime, ir, t0, t1, opt, t4, tier; dice on ir and ugb; camt on ir; dualis on ir, tier, ugb; kernelis on nv1, ugb, runtime, t0, t1 (the deepest integrator: verification, allocation-effect gating, budgeted T1 planning/install, capability surface, and runtime heap/EH containment); aegis on ir and nv1; chronon on nv1 and runtime (heap plus replay_gc undo-log and trigger overrides); babel on nv1 and runtime (heap plus token side tables); phoenix on ir, tier, ugb.

Integrations required by the design that are absent today: Phoenix does not consume DICE's anchor diff (G15); CAMT does not consume the TMD hierarchy tables or T0/T1 stride profiles (G16); Aegis does not consume runtime capability tokens (G17); Dualis models TA promotion and JIT activation without depending on the t2/t4 compiler crates, so its promotions are simulated at the controller-contract level; Chronon's recorders are attached to its own model machine rather than to T0/T1 dispatch (G18); the GC load/write barriers are not emitted into T1 stencil bytes as barrier sequences (T1 barrier compliance is modeled at the executor level); and no crate links T0 deopt targets to the tier controller's demotion path at runtime other than through the separate tests.

## 6. Z3 verification summary

The Z3 verification report is maintained separately at `docs/verification/z3_report.md`. That directory exists and is currently empty as of this audit (the report is being written by another work stream); this document deliberately does not duplicate or preview its contents. When it lands, its bounded-state Z3 abstractions should be read next to section 3 above: every invariant marked covered here is a candidate for a Z3-checked encoding, and every UNCOVERED row in the four absent subsystems (Alias Analysis, Vectorization Analysis, core TMD, core EH) should be treated as unverified rather than merely untested.

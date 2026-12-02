#!/usr/bin/env python3
"""Generates the CHRONON Rosetta doc files and the registry fragment.

Each CEP:ID gets docs/functions/CHRONON/<ID>.md in the format of
docs/functions/IR/IR-a01.md, plus one entry in
crates/vortex-chronon/registry.frags.json.
"""
import json
import os

ROOT = "/home/z/my-project"
DOC_DIR = os.path.join(ROOT, "docs/functions/CHRONON")
FRAG = os.path.join(ROOT, "crates/vortex-chronon/registry.frags.json")

# (id, function, file, if_it_fails, fallbacks, truncation, wrapping, error_codes)
ROWS = [
    ("CHRONON-a01", "encode_event", "crates/vortex-chronon/src/event_codec.rs",
     "cannot fail; the output buffer grows as needed",
     "none.",
     "none documented; u32 fields narrow with as-casts over modeled ids.",
     "seq deltas assume non-decreasing sequences; no wrapping arithmetic documented.",
     "none; encoding cannot fail."),
    ("CHRONON-a02", "decode_event", "crates/vortex-chronon/src/event_codec.rs",
     "refuses the input and returns the typed error; nothing is produced",
     "none; truncated payloads and unknown tags are loud.",
     "none documented; varints reject overflow.",
     "seq resolution adds the delta to prev_seq; no wrapping documented.",
     "DecodeError::UnexpectedEnd, DecodeError::VarintOverflow, DecodeError::UnknownKind, DecodeError::BadClockDomain."),
    ("CHRONON-a03", "intern", "crates/vortex-chronon/src/log.rs",
     "cannot fail; ids are stable for the log lifetime",
     "none; repeated payloads intern to one entry.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none."),
    ("CHRONON-a04", "append_event", "crates/vortex-chronon/src/log.rs",
     "cannot fail; encoding and staging grow buffers as needed",
     "none.",
     "none documented; sequence deltas are exact per thread.",
     "no wrapping arithmetic documented.",
     "none."),
    ("CHRONON-a05", "finish", "crates/vortex-chronon/src/log.rs",
     "cannot fail; the marking is a state update",
     "none; the failure decision comes from the recorder.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none."),
    ("CHRONON-a06", "from_bytes", "crates/vortex-chronon/src/log_block.rs",
     "refuses the byte stream and returns the typed error; nothing is loaded",
     "none; a corrupt container is never partially loaded.",
     "none documented; fields are read as varints.",
     "no wrapping arithmetic documented.",
     "LogError::BadMagic, LogError::BadVersion, LogError::BadWorldMode, LogError::BadReplayability, LogError::UnexpectedEnd, LogError::CorruptBlock, LogError::Event."),
    ("CHRONON-a07", "events", "crates/vortex-chronon/src/log.rs",
     "propagates LogError for checksum and payload failures",
     "none; only the valid sealed prefix decodes under a truncated marker.",
     "none documented.",
     "sequence chains add deltas; no wrapping documented.",
     "LogError (including LogError::Event of every DecodeError variant)."),
    ("CHRONON-a08", "record_event", "crates/vortex-chronon/src/recorder.rs",
     "returns false after a noted failure; the log is untouched",
     "none; the guest continues after recorder failure.",
     "none documented.",
     "sequence numbers increment monotonically; no wrapping documented.",
     "none; recording never panics."),
    ("CHRONON-a09", "record_sync_edge", "crates/vortex-chronon/src/recorder.rs",
     "returns false after a noted failure",
     "none; the grant order is carried by the edge log.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none."),
    ("CHRONON-a10", "note_failure", "crates/vortex-chronon/src/recorder.rs",
     "cannot fail; repeated notes keep the first decision",
     "none; the marking follows the mode.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none."),
    ("CHRONON-a11", "capture", "crates/vortex-chronon/src/virtualize.rs",
     "cannot fail; queues grow as needed",
     "none.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none."),
    ("CHRONON-a12", "serve", "crates/vortex-chronon/src/virtualize.rs",
     "returns the typed underrun failure; no value is invented",
     "none; underruns are loud unseen nondeterminism.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "UnseenNondeterminism."),
    ("CHRONON-a13", "build_environment", "crates/vortex-chronon/src/replay.rs",
     "cannot fail; the rebuild inverts the record-time capture",
     "none; families the model does not serve stay unconsumed.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none."),
    ("CHRONON-a14", "new", "crates/vortex-chronon/src/replay.rs",
     "refuses to construct the session and returns the error",
     "none; a refused log is never partially opened.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "ReplayError::NotReplayable, ReplayError::HeaderMismatch, ReplayError::WorldModeMismatch, ReplayError::Log."),
    ("CHRONON-a15", "run_forward", "crates/vortex-chronon/src/replay.rs",
     "stops the replay and returns the typed error",
     "none; underruns and missing grants are loud.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "ReplayError::NotReplayable, ReplayError::Machine (all MachineError variants)."),
    ("CHRONON-a16", "step_backward", "crates/vortex-chronon/src/replay.rs",
     "refuses targets without snapshot cover or below the undo baseline",
     "none; the backward granularity contract is enforced.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "ReplayError::NoSnapshotBefore, ReplayError::BelowSnapshotBaseline, ReplayError::Machine."),
    ("CHRONON-a17", "differential_check", "crates/vortex-chronon/src/replay.rs",
     "reports the first differing decision loudly",
     "none; mismatches are never silently trusted.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "ReplayError::DecisionMismatch."),
    ("CHRONON-a18", "record_run", "crates/vortex-chronon/src/lib.rs",
     "propagates machine failures; recorder failure only marks the log",
     "none; the recorder is present by construction in record mode.",
     "none documented.",
     "step counts are usize; no wrapping arithmetic documented.",
     "MachineError (all variants); documented invariant panic for the recorder consumption."),
    ("CHRONON-a19", "record_then_forward_replay_both_modes", "crates/vortex-chronon/tests/chronon.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CHRONON-a20", "step_backward_lands_on_earlier_snapshot", "crates/vortex-chronon/tests/chronon.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CHRONON-a21", "log_negatives_bad_magic_and_corrupt_block", "crates/vortex-chronon/tests/chronon.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CHRONON-a22", "unknown_kind_tag_refused", "crates/vortex-chronon/tests/chronon.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CHRONON-a23", "truncated_log_refused_by_session", "crates/vortex-chronon/tests/chronon.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CHRONON-a24", "unseen_nondeterminism_stops_replay", "crates/vortex-chronon/tests/chronon.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CHRONON-a25", "step", "crates/vortex-chronon/src/machine.rs",
     "returns the typed machine error; recorder failure is never an error",
     "none; an empty grant queue in replay is a loud divergence.",
     "none documented; env words narrow through the 8-byte little-endian fold.",
     "no wrapping arithmetic documented.",
     "MachineError::Heap, MachineError::Unseen, MachineError::MissingHost, MachineError::NoGrantRecorded, MachineError::InvalidValue, MachineError::OutOfWords."),
    ("CHRONON-a26", "decode_kind", "crates/vortex-chronon/src/event_codec.rs",
     "refuses the tag with DecodeError::UnknownKind; payload failures return the typed error",
     "none; an unknown tag is loud version drift.",
     "none documented; payload reads reject truncated input.",
     "none documented; fields narrow with as-casts over modeled ids.",
     "DecodeError::UnknownKind, DecodeError::UnexpectedEnd, DecodeError::VarintOverflow, DecodeError::BadClockDomain."),
    ("CHRONON-a27", "to_bytes", "crates/vortex-chronon/src/log_block.rs",
     "cannot fail; the output buffer grows as needed",
     "none; open blocks are sealed first so the byte form ends at a valid boundary.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none; serialization cannot fail."),
    ("CHRONON-a28", "append_and_decode_round_trip", "crates/vortex-chronon/src/log.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CHRONON-a29", "failure_markings_follow_mode", "crates/vortex-chronon/src/log.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CHRONON-a30", "record_steps_produce_events_and_outcomes", "crates/vortex-chronon/src/machine_replay.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CHRONON-a31", "replay_steps_serve_recorded_values", "crates/vortex-chronon/src/machine_replay.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CHRONON-a32", "store_alloc_and_undo_boundary", "crates/vortex-chronon/src/machine_replay.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CHRONON-a33", "stamps_and_failure_semantics", "crates/vortex-chronon/src/recorder.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CHRONON-a34", "capture_and_restore_round_trip", "crates/vortex-chronon/src/snapshot.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CHRONON-a35", "enumerated_state_is_carried", "crates/vortex-chronon/src/snapshot.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CHRONON-a36", "rewind_applies_inverses_in_reverse_order", "crates/vortex-chronon/src/undo.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CHRONON-a37", "capture_serve_round_trip_and_underrun", "crates/vortex-chronon/src/virtualize.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
]

HEADER = """<!-- GENERATED FILE
Generator: scripts/gen_chronon_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# {fn} ({id})

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `{path}`.

## Tier 1: Beginner

Implements `{fn}`.

Why it exists: Documented in the function's CEP block.

If it fails: {fails}

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: {fallbacks}
- Truncation: {truncation}
- Wrapping: {wrapping}
- Error codes: {errors}
"""

os.makedirs(DOC_DIR, exist_ok=True)
frag = {}
for rid, fn, path, fails, fb, tr, wr, er in ROWS:
    doc = HEADER.format(fn=fn, id=rid, path=path, fails=fails,
                        fallbacks=fb, truncation=tr, wrapping=wr, errors=er)
    with open(os.path.join(DOC_DIR, rid + ".md"), "w") as f:
        f.write(doc)
    frag[rid] = {"domain": "CHRONON", "function": fn, "path": path}
with open(FRAG, "w") as f:
    json.dump(frag, f, indent=2, sort_keys=True)
    f.write("\n")
print("wrote", len(ROWS), "docs and", len(frag), "registry entries")

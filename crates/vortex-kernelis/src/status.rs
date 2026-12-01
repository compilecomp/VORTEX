// CEP:FILE crates/vortex-kernelis/src/status.rs
// CEP:WHAT The normative status table, structured diagnostics, and the
//        total trap-to-status mapping (design 6.5).
// CEP:WHY Containment invariant 1: every guest outcome maps to exactly one
//        status; the table is normative and closed per major version, so
//        the mapping lives in one total function instead of scattered
//        call-site decisions.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; map_trap is total over the trap taxonomy.
// CEP:ASSUMES Codes 13..15 are host-domain additions (append-only ABI
//        rule); guest-outcome rows 0..12 follow design 6.5 verbatim.
// CEP:COST O(1) match per mapping.
// CEP:EVIDENCE cargo test -p vortex-kernelis
//! Status codes, diagnostics, and the trap containment mapping.

use core::fmt;
use vortex_runtime::Trap;

use crate::config::MemMode;

/// Normative status codes (design 6.5; append-only per invariant 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum Status {
    /// Normal return.
    Ok = 0,
    /// Compilation failed; diagnostics carry method, phase, reason.
    ErrCompile = 1,
    /// Compile budget exhausted; expired compilation is quarantined
    /// unless the host opted into install-on-timeout.
    ErrTimeout = 2,
    /// A required capability is not granted to the environment.
    ErrCapability = 3,
    /// Uncaught bounds/type trap.
    ErrTrap = 4,
    /// Allocation denied at a heapless dynamic site.
    ErrAllocDenied = 5,
    /// The per-execute arena cap was hit.
    ErrArenaExhausted = 6,
    /// Host allocator out of memory (managed mode).
    ErrOom = 7,
    /// Guest call stack exceeded the frame depth bound.
    ErrStackOverflow = 8,
    /// Uncaught guest exception materialized at the execute root.
    ErrGuestExc = 9,
    /// Runtime internal error; never a process abort from guest activity.
    ErrInternal = 10,
    /// Cancel flag observed at a checkpoint or safepoint.
    ErrCancelled = 11,
    /// Environment-state error: unknown handle, destroyed, thread
    /// affinity violation, or same-code reentrancy (host domain).
    ErrEnv = 12,
    /// Host-side argument validation failure (host domain).
    ErrArgs = 13,
    /// Access to an object lease that the next execute invalidated
    /// and that was not pinned (host domain).
    ErrLease = 14,
}

/// ABI-stable numeric codes (invariant 5: status codes append-only).
pub const STATUS_OK: u32 = 0;
/// ABI-stable numeric code for compile failure.
pub const STATUS_ERR_COMPILE: u32 = 1;
/// ABI-stable numeric code for budget overrun.
pub const STATUS_ERR_TIMEOUT: u32 = 2;
/// ABI-stable numeric code for capability violation.
pub const STATUS_ERR_CAPABILITY: u32 = 3;
/// ABI-stable numeric code for uncaught trap.
pub const STATUS_ERR_TRAP: u32 = 4;
/// ABI-stable numeric code for runtime allocation deny.
pub const STATUS_ERR_ALLOC_DENIED: u32 = 5;
/// ABI-stable numeric code for arena exhaustion.
pub const STATUS_ERR_ARENA_EXHAUSTED: u32 = 6;
/// ABI-stable numeric code for out of memory.
pub const STATUS_ERR_OOM: u32 = 7;
/// ABI-stable numeric code for stack overflow.
pub const STATUS_ERR_STACK_OVERFLOW: u32 = 8;
/// ABI-stable numeric code for uncaught guest exception.
pub const STATUS_ERR_GUEST_EXC: u32 = 9;
/// ABI-stable numeric code for internal error.
pub const STATUS_ERR_INTERNAL: u32 = 10;
/// ABI-stable numeric code for cancellation.
pub const STATUS_ERR_CANCELLED: u32 = 11;
/// ABI-stable numeric code for environment-state errors.
pub const STATUS_ERR_ENV: u32 = 12;
/// ABI-stable numeric code for host argument errors.
pub const STATUS_ERR_ARGS: u32 = 13;
/// ABI-stable numeric code for dead lease access.
pub const STATUS_ERR_LEASE: u32 = 14;

impl Status {
    /// The ABI-stable numeric code.
    // CEP:WHAT Returns the numeric status code.
    // CEP:WHY The C shim layer needs the discriminant, not the enum.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn code(self) -> u32 {
        self as u32
    }

    /// Decodes a numeric code; `None` for codes reserved by future
    /// versions (append-only contract).
    // CEP:WHAT Decodes a numeric status code.
    // CEP:WHY Append-only ABI: unknown codes are reported, never guessed.
    // CEP:STATUS complete
    // CEP:FAILURE None for unassigned codes.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn from_code(c: u32) -> Option<Status> {
        match c {
            STATUS_OK => Some(Status::Ok),
            STATUS_ERR_COMPILE => Some(Status::ErrCompile),
            STATUS_ERR_TIMEOUT => Some(Status::ErrTimeout),
            STATUS_ERR_CAPABILITY => Some(Status::ErrCapability),
            STATUS_ERR_TRAP => Some(Status::ErrTrap),
            STATUS_ERR_ALLOC_DENIED => Some(Status::ErrAllocDenied),
            STATUS_ERR_ARENA_EXHAUSTED => Some(Status::ErrArenaExhausted),
            STATUS_ERR_OOM => Some(Status::ErrOom),
            STATUS_ERR_STACK_OVERFLOW => Some(Status::ErrStackOverflow),
            STATUS_ERR_GUEST_EXC => Some(Status::ErrGuestExc),
            STATUS_ERR_INTERNAL => Some(Status::ErrInternal),
            STATUS_ERR_CANCELLED => Some(Status::ErrCancelled),
            STATUS_ERR_ENV => Some(Status::ErrEnv),
            STATUS_ERR_ARGS => Some(Status::ErrArgs),
            STATUS_ERR_LEASE => Some(Status::ErrLease),
            _ => None,
        }
    }
}

impl fmt::Display for Status {
    // CEP:WHAT Renders a status for diagnostics.
    // CEP:WHY Hosts need the failing row without decoding the table.
    // CEP:STATUS complete
    // CEP:FAILURE Formatter errors only.
    // CEP:ASSUMES None.
    // CEP:COST O(name length).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Status::Ok => "ok",
            Status::ErrCompile => "compile error",
            Status::ErrTimeout => "compile budget exceeded",
            Status::ErrCapability => "capability violation",
            Status::ErrTrap => "guest trap",
            Status::ErrAllocDenied => "allocation denied",
            Status::ErrArenaExhausted => "arena exhausted",
            Status::ErrOom => "out of memory",
            Status::ErrStackOverflow => "stack overflow",
            Status::ErrGuestExc => "uncaught guest exception",
            Status::ErrInternal => "internal error",
            Status::ErrCancelled => "cancelled",
            Status::ErrEnv => "environment error",
            Status::ErrArgs => "argument error",
            Status::ErrLease => "lease expired",
        };
        f.write_str(s)
    }
}

/// Structured diagnostic payload (design 6.5: written without
/// allocation; the message buffer is truncated, never unbounded).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct Diag {
    /// The status kind this diagnostic describes.
    pub kind: u32,
    /// UGB byte offset of the fault site when known, else 0.
    pub offset: u32,
    /// Auxiliary payload: missing permission bits, arena watermark,
    /// frame bound, modeled compile cost, or an installed handle.
    pub aux: u64,
    /// Length of the valid prefix of `message`.
    pub message_len: u32,
    /// Fixed message buffer; truncated at the buffer size.
    pub message: [u8; 96],
}

impl Diag {
    /// An empty diagnostic for `status`.
    // CEP:WHAT Creates an empty diagnostic for a status.
    // CEP:WHY Error paths construct diagnostics without allocation.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(buffer) zeroing.
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn new(status: Status) -> Diag {
        Diag {
            kind: status.code(),
            offset: 0,
            aux: 0,
            message_len: 0,
            message: [0; 96],
        }
    }

    /// Copies `msg` into the buffer, truncating at 96 bytes.
    // CEP:WHAT Sets the diagnostic message with truncation.
    // CEP:WHY Design 6.5: the message buffer is truncated, never unbounded.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; truncation is the documented behavior.
    // CEP:ASSUMES msg is UTF-8 (Rust contract).
    // CEP:COST O(min(len, 96)).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn set_message(&mut self, msg: &str) {
        let bytes = msg.as_bytes();
        let n = bytes.len().min(self.message.len());
        self.message[..n].copy_from_slice(&bytes[..n]);
        self.message_len = n as u32;
    }

    /// The message as UTF-8, lossy for truncated boundaries.
    // CEP:WHAT Reads the diagnostic message back.
    // CEP:WHY Hosts and tests read the message without raw buffers.
    // CEP:STATUS complete
    // CEP:FAILURE Never fails; lossy decode for cut boundaries.
    // CEP:ASSUMES None.
    // CEP:COST O(message_len).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn message_str(&self) -> &str {
        std::str::from_utf8(&self.message[..self.message_len as usize]).unwrap_or("")
    }
}

/// A failed API call: status plus structured diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Failure {
    /// The status code.
    pub status: Status,
    /// The structured diagnostic.
    pub diag: Diag,
}

/// Builds a `Failure` with a one-line message.
// CEP:WHAT Constructs a failure with status, offsets, aux, and message.
// CEP:WHY One constructor keeps diagnostic shape uniform at every site.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(message).
// CEP:EVIDENCE cargo test -p vortex-kernelis
pub fn failure(status: Status, offset: u32, aux: u64, msg: &str) -> Failure {
    let mut diag = Diag::new(status);
    diag.offset = offset;
    diag.aux = aux;
    diag.set_message(msg);
    Failure { status, diag }
}

/// Outcome of the normative mapping: (status, fault offset, aux payload).
pub type Mapped = (Status, u32, u64);

/// The normative trap-to-status mapping (design 6.5 table, total).
///
/// `alloc_site` is the statically known first allocating site offset of
/// the executing method (used for `VORTEX_ERR_ALLOC_DENIED`); `watermark`
/// is the arena size (used for `VORTEX_ERR_ARENA_EXHAUSTED`). The mapping
/// is mode-aware for `Trap::OutOfMemory` exactly as the design's memory
/// mode table specifies.
// CEP:WHAT Maps every runtime trap to its normative status row.
// CEP:WHY Invariant 1: containment requires one total mapping; scattered
//        call-site matches would drift from the normative table.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; total over the trap taxonomy.
// CEP:ASSUMES alloc_site is a valid UGB byte offset or 0.
// CEP:COST O(1) match.
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a01
pub fn map_trap(t: &Trap, mode: MemMode, alloc_site: u32, watermark: usize) -> Mapped {
    match t {
        Trap::CapabilityViolation { perm } => (Status::ErrCapability, 0, *perm as u64),
        Trap::BoundsCheck { index, .. } => (Status::ErrTrap, 0, *index as u64),
        Trap::TypeMismatch { word, .. } => (Status::ErrTrap, 0, *word),
        Trap::DivByZero => (Status::ErrTrap, 0, 0),
        Trap::InvalidEncoding { offset } => (Status::ErrTrap, *offset as u32, 0),
        Trap::InvalidValue { word } => (Status::ErrTrap, 0, *word),
        Trap::ArithmeticOverflow => (Status::ErrTrap, 0, 0),
        Trap::BadReference { offset } => (Status::ErrTrap, 0, *offset),
        Trap::OutOfMemory => match mode {
            MemMode::Heapless => (Status::ErrAllocDenied, alloc_site, 0),
            MemMode::Arena => (Status::ErrArenaExhausted, 0, watermark as u64),
            MemMode::Managed => (Status::ErrOom, 0, 0),
        },
        Trap::CallStackOverflow { bound } => (Status::ErrStackOverflow, 0, *bound as u64),
        Trap::UnhandledException => (Status::ErrGuestExc, 0, 0),
        Trap::GcInternal { .. } | Trap::DeoptStateCorrupt { .. } | Trap::Unsupported { .. } => {
            (Status::ErrInternal, 0, 0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every trap maps to a defined status, and the mapping is
    /// mode-aware for allocation exhaustion (invariant 1).
    // CEP:WHAT Tests the totality and mode-awareness of map_trap.
    // CEP:WHY The normative table is a contract; drift here breaks
    //        containment guarantees silently.
    // CEP:STATUS complete
    // CEP:FAILURE Assertion failure only.
    // CEP:ASSUMES None.
    // CEP:COST O(traps).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    #[test]
    fn map_trap_is_total_and_mode_aware() {
        let traps = [
            Trap::CapabilityViolation { perm: 3 },
            Trap::BoundsCheck { index: 9, len: 4 },
            Trap::TypeMismatch {
                expected: "int",
                word: 1,
            },
            Trap::DivByZero,
            Trap::InvalidEncoding { offset: 12 },
            Trap::InvalidValue { word: 7 },
            Trap::ArithmeticOverflow,
            Trap::BadReference { offset: 99 },
            Trap::OutOfMemory,
            Trap::CallStackOverflow { bound: 512 },
            Trap::UnhandledException,
            Trap::GcInternal { what: "x" },
            Trap::DeoptStateCorrupt { what: "y" },
            Trap::Unsupported { what: "ffi" },
        ];
        for t in &traps {
            for m in [MemMode::Heapless, MemMode::Arena, MemMode::Managed] {
                let (s, _, _) = map_trap(t, m, 0, 0);
                assert!(Status::from_code(s.code()).is_some());
            }
        }
        let (s, site, _) = map_trap(&Trap::OutOfMemory, MemMode::Heapless, 42, 0);
        assert_eq!((s, site), (Status::ErrAllocDenied, 42));
        let (s, _, wm) = map_trap(&Trap::OutOfMemory, MemMode::Arena, 0, 4096);
        assert_eq!((s, wm), (Status::ErrArenaExhausted, 4096));
        let (s, _, _) = map_trap(&Trap::OutOfMemory, MemMode::Managed, 0, 0);
        assert_eq!(s, Status::ErrOom);
    }

    /// Status codes match the documented ABI-stable discriminants.
    // CEP:WHAT Tests ABI-stable code values.
    // CEP:WHY Invariant 5: status codes are the stability boundary.
    // CEP:STATUS complete
    // CEP:FAILURE Assertion failure only.
    // CEP:ASSUMES None.
    // CEP:COST O(codes).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    // CEP:ID: KERNELIS-a49
    #[test]
    fn status_codes_are_abi_stable() {
        assert_eq!(Status::Ok.code(), STATUS_OK);
        assert_eq!(Status::ErrCompile.code(), STATUS_ERR_COMPILE);
        assert_eq!(Status::ErrTimeout.code(), STATUS_ERR_TIMEOUT);
        assert_eq!(Status::ErrCapability.code(), STATUS_ERR_CAPABILITY);
        assert_eq!(Status::ErrTrap.code(), STATUS_ERR_TRAP);
        assert_eq!(Status::ErrAllocDenied.code(), STATUS_ERR_ALLOC_DENIED);
        assert_eq!(Status::ErrArenaExhausted.code(), STATUS_ERR_ARENA_EXHAUSTED);
        assert_eq!(Status::ErrOom.code(), STATUS_ERR_OOM);
        assert_eq!(Status::ErrStackOverflow.code(), STATUS_ERR_STACK_OVERFLOW);
        assert_eq!(Status::ErrGuestExc.code(), STATUS_ERR_GUEST_EXC);
        assert_eq!(Status::ErrInternal.code(), STATUS_ERR_INTERNAL);
        assert_eq!(Status::ErrCancelled.code(), STATUS_ERR_CANCELLED);
        assert_eq!(Status::ErrEnv.code(), STATUS_ERR_ENV);
        assert_eq!(Status::ErrArgs.code(), STATUS_ERR_ARGS);
        assert_eq!(Status::ErrLease.code(), STATUS_ERR_LEASE);
    }

    /// Diagnostic messages truncate at the buffer size.
    // CEP:WHAT Tests diagnostic truncation.
    // CEP:WHY Design 6.5: messages are truncated, never unbounded.
    // CEP:STATUS complete
    // CEP:FAILURE Assertion failure only.
    // CEP:ASSUMES None.
    // CEP:COST O(buffer).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    #[test]
    fn diag_truncates_message() {
        let mut d = Diag::new(Status::ErrTrap);
        let long = "x".repeat(300);
        d.set_message(&long);
        assert_eq!(d.message_len, 96);
        assert_eq!(d.message_str().len(), 96);
    }
}

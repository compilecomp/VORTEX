// CEP:FILE crates/vortex-passes-ipc/src/lib.rs
// CEP:WHAT Crate root for the interprocedural and affine pass family:
//        loop-higher transforms (catalogue 106-115), interprocedural
//        analysis and whole-program transforms (116-150), and the
//        memory-layout family (151-160), all over the ET-SoN graph.
// CEP:WHY Part II requires every catalogue item to exist as a real,
//        deterministic, tested pass with an owning module and a typed
//        result the pipeline can be audited against.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE See the per-module CEP:FAILURE fields; analyses return facts
//        and plans, transforms preserve verifier validity by construction
//        rules documented per pass.
// CEP:ASSUMES Inputs are valid ET-SoN graphs (vortex_ir::verify passes)
//        unless a pass documents a narrower contract.
// CEP:COST Each pass documents its complexity; the family total is bounded
//        by the sum of the per-pass budgets.
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
//! Interprocedural and affine pass family (catalogue items 106-160).
//!
//! # Edge-slot conventions
//!
//! The ET-SoN opcodes do not pin every operand slot, so this crate fixes
//! the following conventions, assumed by every interprocedural pass:
//!
//! - An `Invoke` node's `data[0]` is the callee reference. A direct call
//!   carries `ConstInt(function_id)` where the id indexes
//!   [`Module::funcs`]. A dynamic (virtual) call carries any other
//!   producer, typically a `Load` of the dispatch table entry.
//!   `data[1..]` are the actual arguments, and `except` lists handler
//!   regions.
//! - A callee formal `i` is represented as `TupleExtract` with
//!   `data = [Start, ConstInt(i)]`.
//! - An aggregate field access on a base pointer carries the field offset
//!   as a trailing `ConstInt`: `Load` with `data = [base, ConstInt(off)]`
//!   reads field `off`; `Store` with
//!   `data = [base, ConstInt(off), value]` writes it. Plain accesses have
//!   no offset operand.
//!
//! # Model passes
//!
//! LTO, ThinLTO, PGO and AutoFDO (catalogue 134-137) are implemented as
//! summary-exchange and profile-consumption models over typed in-crate
//! structures, not as binaries or file-format parsers. Each such function
//! says so; for a JIT pass library this is the intended reading of the
//! catalogue: summaries cross module boundaries as typed values, and
//! profiles are consumed as weights, never as foreign executables.
//!
//! The modules mirror the catalogue sections: [`loop_higher`] owns items
//! 106-115, [`interprocedural`] owns 116-150, and [`memory_low`] owns
//! 151-160 (analysis side; the GC barrier rewrite itself belongs to the
//! memory-family crate and is only annotated here).

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod interprocedural;
pub mod loop_analysis;
pub mod loop_higher;
pub mod memory_low;

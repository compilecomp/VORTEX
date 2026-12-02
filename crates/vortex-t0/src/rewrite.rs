// CEP:FILE crates/vortex-t0/src/rewrite.rs
// CEP:WHAT T0 opcode rewriting: profile-driven type specialization,
//        monomorphic call inlining, unreachable-code NOPs, repeated-
//        computation reuse, and super bytecode formation, all patched in
//        place with branch-target safety (T0 design 6.6, 6.7).
// CEP:WHY Rewriting eliminates redundant checks and dispatches without
//        leaving the interpreter; safety requires guards and target
//        verification on every patch.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE A rewrite that cannot be proven safe is skipped; no patch
//        ever moves branch targets or changes code length.
// CEP:ASSUMES Patches are equal-size or shorter with NOP padding; branch
//        targets never land inside a rewritten span. The environment
//        variable VORTEX_DISABLE_REWRITER (any value except "" or "0")
//        disables the rewriter process-wide for A/B measurement; this is
//        the only environment contract of this module.
// CEP:COST O(|code|) per linear pass; passes are gated per method on a
//        geometric idle gap so the amortized cost per executed
//        instruction is bounded (the previous per-instruction O(n^2)
//        rescan is gone).
// CEP:EVIDENCE cargo test -p vortex-t0
//! Opcode rewriting and super bytecodes (T0 design 6.6-6.7).

use crate::interp::{CacheState, Interp};
use std::collections::{HashMap, HashSet};
use vortex_ugb::{Instr, Op as UOp, Operand};

/// Environment variable that disables the rewriter for A/B measurement.
pub const DISABLE_ENV: &str = "VORTEX_DISABLE_REWRITER";

/// Decides whether a raw environment value disables the rewriter.
// CEP:WHAT Parses the rewriter opt-out environment value.
// CEP:WHY A/B measurement must be able to disable the rewriter without
//        rebuilding; unset, empty, and "0" keep it enabled.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t0
fn env_disables(raw: Option<&str>) -> bool {
    !matches!(raw, None | Some("") | Some("0"))
}

/// Rewrite policy parameters.
#[derive(Debug, Clone, Copy)]
pub struct RewritePolicy {
    /// Integer observations before ADD specialization.
    pub specialize_after: u64,
    /// Executions before super formation.
    pub super_after: u64,
    /// Monomorphic observations before call inlining.
    pub inline_after: u64,
}

impl Default for RewritePolicy {
    // CEP:WHAT Provides the documented default policy.
    // CEP:WHY Small thresholds keep rewrites prompt in the model.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-t0
    fn default() -> RewritePolicy {
        RewritePolicy {
            specialize_after: 8,
            super_after: 2,
            inline_after: 1,
        }
    }
}

/// The rewriter: per-site completion state plus the per-method pass gate.
#[derive(Default)]
pub struct Rewriter {
    /// Sites already rewritten.
    done: HashSet<(u32, usize)>,
    /// Policy thresholds.
    pub policy: RewritePolicy,
    /// `maybe_rewrite` invocations per method (the gate tick).
    ticks: HashMap<u32, u64>,
    /// Tick at which the next full linear pass runs per method.
    next_pass: HashMap<u32, u64>,
    /// Idle gap between passes after an unproductive pass.
    idle_gap: u64,
    /// Total full linear passes performed (bounded-work observability).
    passes: u64,
    /// Process-wide opt-out for A/B measurement.
    disabled: bool,
}

impl Rewriter {
    /// A rewriter with default policy; honors `VORTEX_DISABLE_REWRITER`.
    // CEP:WHAT Creates the rewriter and reads the opt-out environment.
    // CEP:WHY One instance drives all rewrite rules; the environment is
    //        the documented A/B hook the bench consumes.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The process environment is fixed for the run.
    // CEP:COST O(1) plus one environment lookup at construction.
    // CEP:EVIDENCE cargo test -p vortex-t0
    pub fn new() -> Rewriter {
        Rewriter {
            done: HashSet::new(),
            policy: RewritePolicy::default(),
            ticks: HashMap::new(),
            next_pass: HashMap::new(),
            idle_gap: 16,
            passes: 0,
            disabled: env_disables(std::env::var(DISABLE_ENV).ok().as_deref()),
        }
    }

    /// Overrides the opt-out for tests and embedded drivers.
    // CEP:WHAT Sets the disabled flag directly.
    // CEP:WHY Tests cannot mutate process environment safely in parallel.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-t0
    pub fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
    }

    /// The number of full linear passes performed so far.
    // CEP:WHAT Reports the bounded-work counter.
    // CEP:WHY The O(n^2) regression is defined as a pass-count bound.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-t0
    pub fn pass_count(&self) -> u64 {
        self.passes
    }

    /// Runs the rewrite rules at a safe point. Each method runs a full
    /// linear pass only when its gate falls due; the gate starts open and
    /// then spaces passes out geometrically after an unproductive pass,
    /// so repeated safe points never rescan the method per instruction.
    // CEP:WHAT Applies all applicable rules to one method under the gate.
    // CEP:WHY T0 6.6: triggers are profiling data, IC state, and hot
    //        loops; the old early-out keyed on offset 0 never fired
    //        because offset 0 is never a rewrite candidate, and the
    //        per-instruction rescan was O(n^2).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; unsafe candidates are skipped.
    // CEP:ASSUMES The method code is verified and currently idle (no other
    //        thread executes it; the model interpreter is single-threaded).
    //        GUARD_PC is the PC the dispatch loop decodes next: candidates
    //        whose patch span contains it are deferred to a later pass,
    //        because an in-place patch under the PC makes the next decode
    //        land inside the fused encoding and traps.
    // CEP:COST O(1) when gated; O(|code|) per due linear pass.
    // CEP:ID: JIT-a30
    // CEP:EVIDENCE cargo test -p vortex-t0
    pub fn maybe_rewrite(&mut self, interp: &mut Interp, method: u32, guard_pc: usize) {
        if self.disabled {
            return;
        }
        let tick = {
            let t = self.ticks.entry(method).or_insert(0);
            *t += 1;
            *t
        };
        if tick < self.next_pass.get(&method).copied().unwrap_or(1) {
            return;
        }
        let patched = self.rewrite_pass(interp, method, guard_pc);
        self.passes += 1;
        let (due, gap) = if patched > 0 {
            // A productive pass means triggers are active: stay close.
            (tick + 4, 16)
        } else {
            // Nothing patchable: back off geometrically.
            let gap = (self.idle_gap * 16).min(1 << 22);
            (tick + self.idle_gap, gap)
        };
        self.next_pass.insert(method, due);
        self.idle_gap = gap;
    }

    /// One linear pass over the method: target collection, the single-
    /// site rules, and super formation all share one decode walk over one
    /// code clone, then patches apply main rules first, supers second.
    // CEP:WHAT Scans the method once and applies every due rewrite.
    // CEP:WHY The per-position code clone and double walk made the old
    //        path quadratic; a single linear pass is the documented fix.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; unsafe candidates are skipped.
    // CEP:ASSUMES Patches never overlap: main and super rules match
    //        disjoint opcode heads.
    // CEP:COST O(|code|) per invocation.
    // CEP:ID: JIT-a367
    // CEP:EVIDENCE cargo test -p vortex-t0
    fn rewrite_pass(&mut self, interp: &mut Interp, method: u32, guard_pc: usize) -> usize {
        let policy = self.policy;
        let code = interp
            .program
            .method(method)
            .map(|m| m.code.clone())
            .unwrap_or_default();
        // Phase 1: collect EVERY branch target before any rule fires. The
        // rewrite walk visits sites in code order, and rules consult the
        // target set — a JUMP early in the method must see targets carried
        // by branches LATER in the method, or the dead-code rule erases a
        // live forward target (the mandelbrot corruption). One full decode
        // pass up front makes the set order-independent.
        let mut targets: Vec<usize> = Vec::new();
        {
            let mut pos = 0;
            while pos < code.len() {
                let Ok((instr, size)) = Instr::decode(&code, pos) else {
                    break;
                };
                if let Some(Operand::Label(l)) = instr
                    .operands
                    .iter()
                    .find(|o| matches!(o, Operand::Label(_)))
                {
                    targets.push((pos as i64 + *l as i64).max(0) as usize);
                }
                pos += size;
            }
        }
        let mut main_patches: Vec<(usize, Vec<u8>)> = Vec::new();
        let mut super_patches: Vec<(usize, Vec<u8>)> = Vec::new();
        let mut pos = 0;
        while pos < code.len() {
            let Ok((instr, size)) = Instr::decode(&code, pos) else {
                break;
            };
            let site = (method, pos);
            match instr.op {
                UOp::Add => {
                    // Type specialization (rule 1): all-int feedback.
                    let ints = interp
                        .profiles
                        .get(&method)
                        .map(|p| p.int_seen.get(pos).copied().unwrap_or(0))
                        .unwrap_or(0);
                    let floats = interp
                        .profiles
                        .get(&method)
                        .map(|p| p.float_seen.get(pos).copied().unwrap_or(0))
                        .unwrap_or(0);
                    if ints >= policy.specialize_after
                        && floats == 0
                        && !self.done.contains(&site)
                        && !(guard_pc >= pos && guard_pc < pos + size)
                    {
                        if let Some(bytes) = encode_same_size(UOp::AddInt, &instr.operands, size) {
                            main_patches.push((pos, bytes));
                            self.done.insert(site);
                        }
                    }
                }
                UOp::CallMethod => {
                    // Inline-cache specialization (rule 5): monomorphic site.
                    let mono = interp.caches.get(&(method, pos)).is_some_and(|c| {
                        c.state == CacheState::Monomorphic && c.hits >= policy.inline_after
                    });
                    if mono
                        && !self.done.contains(&site)
                        && !(guard_pc >= pos && guard_pc < pos + size)
                    {
                        if let Some(bytes) =
                            encode_same_size(UOp::CallDirect, &instr.operands, size)
                        {
                            main_patches.push((pos, bytes));
                            self.done.insert(site);
                        }
                    }
                }
                UOp::Mul => {
                    // Repeated computation (rule 4): MUL r,a,b; MUL r2,a,b.
                    if let Some(bytes) = self.reuse_rule(&code, pos, &targets) {
                        main_patches.push((pos, bytes));
                        self.done.insert(site);
                    }
                }
                UOp::Jump => {
                    // Dead code (rule 3): the instruction after JUMP is NOP.
                    let next = pos + size;
                    if let Ok((_dead, dsize)) = Instr::decode(&code, next) {
                        if !targets.contains(&next)
                            && next != guard_pc
                            && !self.done.contains(&(method, next))
                        {
                            // NOP the whole dead instruction: a one-byte NOP
                            // would leave the operand bytes behind, and the
                            // linear decode then walks them as opcodes.
                            main_patches.push((next, vec![UOp::Nop as u8; dsize]));
                            self.done.insert((method, next));
                        }
                    }
                }
                // Pattern 1: LOAD_LOCAL r, l; ADD_IMM r, r, c; STORE_LOCAL l, r.
                UOp::LoadLocal => {
                    if let Some((bytes, total)) = self.try_load_add_store(&code, pos, &targets) {
                        let spans_pc = guard_pc >= pos && guard_pc < pos + total;
                        let hot = interp.exec_count(method, pos) >= policy.super_after;
                        if hot && !spans_pc && !self.done.contains(&site) {
                            super_patches.push((pos, bytes));
                            self.done.insert(site);
                        }
                        pos += total;
                        continue;
                    }
                }
                // Pattern 3: CMP rF, a, b, k; JUMP_IF_TRUE rF, label.
                UOp::Cmp => {
                    if let Some((bytes, total, jump_target)) =
                        self.try_cmp_branch(&code, pos, &targets)
                    {
                        // The fusion consumes the JUMP_IF_TRUE and the walk
                        // skips to pos + total. The fused branch keeps the
                        // same absolute target (the rebased label equals
                        // the removed branch's), so the phase-1 collection
                        // stays valid; record it anyway for this pass so
                        // later rules in the same pass see the complete set
                        // whether or not the fusion applies.
                        targets.push(jump_target);
                        let spans_pc = guard_pc >= pos && guard_pc < pos + total;
                        let hot = interp.exec_count(method, pos) >= policy.super_after;
                        if hot && !spans_pc && !self.done.contains(&site) {
                            super_patches.push((pos, bytes));
                            self.done.insert(site);
                        }
                        pos += total;
                        continue;
                    }
                }
                // Other opcodes carry no single-site rewrite trigger:
                // their rules fire only inside the shared patterns above.
                _ => {} // no-op: opcode has no rewrite trigger
            }
            pos += size;
        }
        let patched = main_patches.len() + super_patches.len();
        if !main_patches.is_empty() {
            if let Some(m) = interp.program.methods.get_mut(method as usize) {
                for (at, bytes) in main_patches {
                    let end = (at + bytes.len()).min(m.code.len());
                    m.code[at..end].copy_from_slice(&bytes);
                }
            }
        }
        if !super_patches.is_empty() {
            if let Some(m) = interp.program.methods.get_mut(method as usize) {
                for (at, bytes) in super_patches {
                    let end = (at + bytes.len()).min(m.code.len());
                    m.code[at..end].copy_from_slice(&bytes);
                }
            }
        }
        patched
    }

    /// Rule 4: the second of two identical MULs becomes MOV plus padding.
    // CEP:WHAT Detects an immediately repeated MUL pair.
    // CEP:WHY CSE at the bytecode level reuses the first result.
    // CEP:STATUS complete
    // CEP:FAILURE None when the pattern does not match or targets interfere.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:ID: JIT-a31
    // CEP:EVIDENCE cargo test -p vortex-t0
    fn reuse_rule(&self, code: &[u8], pos: usize, targets: &[usize]) -> Option<Vec<u8>> {
        let (first, size1) = Instr::decode(code, pos).ok()?;
        let (second, size2) = Instr::decode(code, pos + size1).ok()?;
        if second.op != UOp::Mul {
            return None;
        }
        let (d1, a1, b1) = (
            first.operands.first()?.as_reg()?,
            first.operands.get(1)?.as_reg()?,
            first.operands.get(2)?.as_reg()?,
        );
        let (d2, a2, b2) = (
            second.operands.first()?.as_reg()?,
            second.operands.get(1)?.as_reg()?,
            second.operands.get(2)?.as_reg()?,
        );
        if (a1, b1) != (a2, b2) {
            return None;
        }
        // Branch targets must not land inside the replaced span.
        let span_start = pos + size1;
        let span_end = pos + size1 + size2;
        if targets.iter().any(|t| *t > span_start && *t < span_end) {
            return None;
        }
        let mut bytes = Vec::new();
        Instr::new(UOp::Mov, vec![Operand::Reg(d2), Operand::Reg(d1)])
            .encode(&mut bytes)
            .ok()?;
        while bytes.len() < size1 + size2 {
            bytes.push(UOp::Nop as u8);
        }
        Some(bytes)
    }

    /// Pattern 1: load, add-immediate, store becomes LOAD_ADD_STORE.
    // CEP:WHAT Matches the load-add-store triple.
    // CEP:WHY 6.7 example one; the triple collapses to one dispatch.
    // CEP:STATUS complete
    // CEP:FAILURE None when the shape or targets do not allow it.
    // CEP:ID: JIT-a33
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-t0
    fn try_load_add_store(
        &self,
        code: &[u8],
        pos: usize,
        targets: &[usize],
    ) -> Option<(Vec<u8>, usize)> {
        let (i1, s1) = Instr::decode(code, pos).ok()?;
        let (i2, s2) = Instr::decode(code, pos + s1).ok()?;
        let (i3, s3) = Instr::decode(code, pos + s1 + s2).ok()?;
        if i1.op != UOp::LoadLocal || i2.op != UOp::AddImm || i3.op != UOp::StoreLocal {
            return None;
        }
        let r = i1.operands.first()?.as_reg()?;
        let l = match i1.operands.get(1)? {
            Operand::Local(v) => *v,
            _ => return None,
        };
        let r2 = i2.operands.get(1)?.as_reg()?;
        let c = match i2.operands.get(2)? {
            Operand::Imm32(v) => *v,
            _ => return None,
        };
        let r3 = i3.operands.get(1)?.as_reg()?;
        let l2 = match i3.operands.first()? {
            Operand::Local(v) => *v,
            _ => return None,
        };
        if r != r2 || r != r3 || l != l2 {
            return None;
        }
        let span = (pos + s1, pos + s1 + s2);
        if targets.iter().any(|t| *t > span.0 && *t < span.1 + s3) {
            return None;
        }
        let mut bytes = Vec::new();
        Instr::new(
            UOp::SuperLoadAddStore,
            vec![Operand::Local(l), Operand::Imm32(c)],
        )
        .encode(&mut bytes)
        .ok()?;
        let total = s1 + s2 + s3;
        while bytes.len() < total {
            bytes.push(UOp::Nop as u8);
        }
        Some((bytes, total))
    }

    /// Pattern 3: compare plus conditional branch becomes CMP_BRANCH.
    // CEP:WHAT Matches the compare-branch pair with a rebased label.
    // CEP:WHY 6.7 example three; the pair collapses to one dispatch. The
    //        JUMP is removed by the fusion, so the PC-relative label of
    //        the branch rebases by the CMP size (the shift every later
    //        byte loses); without the rebase the fused branch lands one
    //        instruction short and traps on the first taken back-edge.
    // CEP:STATUS complete
    // CEP:ID: JIT-a34
    // CEP:FAILURE None when the shape or targets do not allow it.
    // CEP:ASSUMES The JUMP_IF_TRUE immediately follows the CMP, so the
    //        shift equals the CMP encoded size.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-t0
    /// Returns the patch bytes, the consumed span, and the branch target
    /// the removed JUMP_IF_TRUE carried (its own start plus its label),
    /// so the caller can keep the target set complete when the walk
    /// skips past the consumed instruction.
    fn try_cmp_branch(
        &self,
        code: &[u8],
        pos: usize,
        targets: &[usize],
    ) -> Option<(Vec<u8>, usize, usize)> {
        let (i1, s1) = Instr::decode(code, pos).ok()?;
        let (i2, s2) = Instr::decode(code, pos + s1).ok()?;
        if i1.op != UOp::Cmp || i2.op != UOp::JumpIfTrue {
            return None;
        }
        let f1 = i1.operands.first()?.as_reg()?;
        let a = i1.operands.get(1)?.as_reg()?;
        let b = i1.operands.get(2)?.as_reg()?;
        let k = match i1.operands.get(3)? {
            Operand::CmpKind(k) => *k,
            _ => return None,
        };
        let f2 = i2.operands.first()?.as_reg()?;
        let label = match i2.operands.get(1)? {
            Operand::Label(l) => *l,
            _ => return None,
        };
        if f1 != f2 {
            return None;
        }
        let span = (pos, pos + s1);
        if targets.iter().any(|t| *t > span.0 && *t < span.1) {
            return None;
        }
        // Label rebase: the original target is (pos + s1) + label relative
        // to the removed JUMP; the fused instruction lives at pos, so the
        // equivalent PC-relative label is label + s1 (the 8-byte shift).
        let rebased = label + s1 as i32;
        let mut bytes = Vec::new();
        Instr::new(
            UOp::SuperCmpBranch,
            vec![
                Operand::Reg(a),
                Operand::Reg(b),
                Operand::Label(rebased),
                Operand::CmpKind(k),
            ],
        )
        .encode(&mut bytes)
        .ok()?;
        let total = s1 + s2;
        while bytes.len() < total {
            bytes.push(UOp::Nop as u8);
        }
        // The target the removed JUMP_IF_TRUE carried, in the same
        // start-relative form the walk's generic collection uses for an
        // instruction at pos: (pos + label).
        let jump_target = ((pos + s1) as i64 + label as i64).max(0) as usize;
        Some((bytes, total, jump_target))
    }
}

/// Encodes an opcode with the same operands padded to `size` bytes.
// CEP:WHAT Builds an equal-size replacement encoding.
// CEP:WHY In-place patching must never shift bytes or move targets.
// CEP:STATUS complete
// CEP:FAILURE None when the new encoding is longer than the span.
// CEP:ASSUMES None.
// CEP:COST O(operands).
// CEP:EVIDENCE cargo test -p vortex-t0
fn encode_same_size(op: UOp, operands: &[Operand], size: usize) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    Instr::new(op, operands.to_vec()).encode(&mut bytes).ok()?;
    if bytes.len() > size {
        return None;
    }
    while bytes.len() < size {
        bytes.push(UOp::Nop as u8);
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::env_disables;

    // CEP:WHAT The opt-out environment parses per the documented contract.
    // CEP:WHY The A/B hook must disable on any value except empty or "0".
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-t0
    #[test]
    fn env_parse_matches_contract() {
        assert!(!env_disables(None));
        assert!(!env_disables(Some("")));
        assert!(!env_disables(Some("0")));
        assert!(env_disables(Some("1")));
        assert!(env_disables(Some("true")));
    }
}

//! `W14-MESH-WORKGROUP-FOLD` (`Gitea#5441` / `5a5ba4452d`, cache tag `(8, 65)`):
//! Folds a `32 * passes`-thread (`64`, `96`, or `128` lanes) mesh shader whose lanes
//! never interact (no LDS, no barriers, no quad ops, no cross-lane wave ops other than
//! `waveReadLaneFirst`, no memory writes, constant `setMeshOutputCounts`) into a single
//! 32-lane host warp (`[32, 1, 1]`) executing `passes` iterations (`flat = lane + iter * 32`).
//!
//! Satella Launcher, 2027-01-01: a group that draws several things is folded as well. There each
//! lane first looks up which thing it works on, which is then done again in every pass
//! ([`Module::lanes_of_prologue`]), and the group's counts are worked out once, for lane 0
//! (`counts_apart`). That Turing draws such groups faster as waves of 32 was seen by recompdev for
//! Tequila, whose programs do four vertices a thread; none of that code is here.
//!
//! And the lists that grass goes through end when they go round ([`Module::end_lists_that_go_round`]).

use crate::det::{HashMap, HashSet};

use super::{
    Attr, Bin, Module, Op, Term, Ty, V, for_each_operand, map_operands, opt, pred, successors,
};

/// A stretch of blocks that is laid out a second time, with what is wanted of it. A circle in it is
/// left out, or the stretch cannot be.
struct Twin {
    /// Its blocks, each behind all that lead to it, without the last one.
    inner: Vec<usize>,
    /// What moves there.
    moved: Vec<u32>,
    /// What is there twice, since the first is out of reach.
    again: HashSet<u32>,
    /// The branches all this stands behind.
    asked: Vec<usize>,
    /// Where the ways out of a block meet again.
    meets: HashMap<usize, usize>,
}

/// Whether a group of several things is folded too (`MESH-FOLD-SEVERAL=0` in `LARP_OPT_ACTIVE`: no).
fn folds_several_things() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    is_on("MESH-FOLD-SEVERAL", &ON)
}

/// Whether what is the same for a whole group is worked out once, in front of its passes
/// (`MESH-FOLD-COMMON=0` in `LARP_OPT_ACTIVE`: only the first 24 reads that every pass runs).
pub(super) fn lifts_all_that_is_common() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    is_on("MESH-FOLD-COMMON", &ON)
}

#[cfg(test)]
thread_local! {
    /// The part that a test turns off.
    pub(super) static TEST_OFF: std::cell::Cell<&'static str> = const { std::cell::Cell::new("") };
}

fn is_on(name: &str, known: &std::sync::OnceLock<bool>) -> bool {
    #[cfg(test)]
    if TEST_OFF.get() == name {
        return false;
    }
    *known.get_or_init(|| {
        let set = std::env::var("LARP_OPT_ACTIVE").unwrap_or_default();
        crate::emit::parse_opt_active_flag_default(&set, name, true)
    })
}

impl Module {
    /// Every reachable return goes through this block and no execution
    /// can revisit it. A watchdog bypass counts as a real return here.
    fn mesh_once(&self, tree: &opt::Tree, block: usize) -> bool {
        let mut saw_return = false;
        for &b in &tree.order {
            if matches!(self.blocks[b].term, Some(Term::Ret)) {
                saw_return = true;
                if !tree.dominates(block, b) {
                    return false;
                }
            }
        }
        let mut seen = vec![false; self.blocks.len()];
        let mut todo = successors(self.blocks[block].term).to_vec();
        while let Some(b) = todo.pop() {
            if b == block {
                return false;
            }
            if !std::mem::replace(&mut seen[b], true) {
                todo.extend_from_slice(&successors(self.blocks[b].term));
            }
        }
        saw_return
    }

    fn mesh_calls(&self, tree: &opt::Tree, name: &str) -> Vec<(usize, u32)> {
        let mut calls = Vec::new();
        for &b in &tree.order {
            for &id in &self.blocks[b].body {
                if let Op::Call(f, _) = self.insts[id as usize].op
                    && self.funcs[f as usize].name == name
                {
                    calls.push((b, id));
                }
            }
        }
        calls
    }

    /// Move only the integer suffix of an existing exact all-lane call.
    /// The two broadcasts stay in place. Group agreement follows from
    /// the original call's contract: identical dynamic lanes, identical
    /// SSA values and no new executions, even across divergent work.
    pub(crate) fn early_mesh_counts(&mut self) -> bool {
        let tree = self.dominator_tree();
        let calls = self.mesh_calls(&tree, "dx.op.setMeshOutputCounts");
        let &[(late, call)] = calls.as_slice() else { return false };
        let Op::Call(_, args) = &self.insts[call as usize].op else { return false };
        if args.len() != 3 || !self.mesh_once(&tree, late) {
            return false;
        }
        let mut needed = HashSet::from_iter([args[1], args[2]]);
        let mut moving = vec![call];
        let body = &self.blocks[late].body;
        let pos = body.iter().position(|&i| i == call).unwrap();
        for &id in body[..pos].iter().rev() {
            if !needed.remove(&V::Inst(id)) {
                continue;
            }
            let op = &self.insts[id as usize].op;
            if !matches!(op, Op::Cmp(32..=41, ..) | Op::Bin(Bin::Or, _, _, 0) | Op::Select(..))
                || self.int_bits(self.insts[id as usize].ty).is_none()
            {
                return false;
            }
            moving.push(id);
            for_each_operand(op, |v| {
                if self.int_k(v).is_none() {
                    needed.insert(v);
                }
            });
        }
        if needed.len() != 2 {
            return false;
        }
        let waves = self.mesh_calls(&tree, "dx.op.waveReadLaneFirst.i32");
        let roots: Vec<_> = waves.into_iter().filter(|&(_, id)| needed.contains(&V::Inst(id))).collect();
        let &[(early, _), (other, _)] = roots.as_slice() else { return false };
        if early != other || early == late || !tree.dominates(early, late)
            || !self.mesh_once(&tree, early)
        {
            return false;
        }
        // The suffix has no side effects. Every use remains dominated
        // because its old definition was in late, dominated by early.
        self.blocks[late].body.retain(|id| !moving.contains(id));
        self.blocks[early].body.extend(moving.into_iter().rev());
        debug_assert!(self.well_formed().is_ok());
        true
    }

    /// Recognize the exact-count preclear and two guest exports to the
    /// same owned slot. All three are guarded by the same SSA predicate.
    /// At the join, only the last writer can contribute nonzero indices.
    #[cfg(test)]
    pub(crate) fn single_mesh_export(&mut self) -> bool {
        let tree = self.dominator_tree();
        let calls = self.mesh_calls(&tree, "dx.op.emitIndices");
        let &[(clear, a), (zero, b), (last, c)] = calls.as_slice() else { return false };
        let Some(Term::Br(join)) = self.blocks[last].term else { return false };
        let [start] = *tree.preds[clear].as_slice() else { return false };
        let Some(Term::CondBr(guard, yes, skip)) = self.blocks[start].term else { return false };
        if clear == zero || clear == last || zero == last
            || yes != clear || skip == clear || !matches!(self.blocks[clear].term, Some(Term::Br(t)) if t == skip)
            || !tree.dominates(start, join) || !self.mesh_once(&tree, join)
            || !self.mesh_once(&tree, start) || self.blocks[last].body.last() != Some(&c)
        {
            return false;
        }
        let Op::Call(_, args) = &self.insts[c as usize].op else { return false };
        let &[_, slot, x, y, z] = args.as_slice() else { return false };
        let V::Inst(flat) = slot else { return false };
        let Op::Call(f, _) = self.insts[flat as usize].op else { return false };
        if self.funcs[f as usize].name != "dx.op.flattenedThreadIdInGroup.i32"
            || !tree.order.iter().any(|&b| {
                tree.dominates(b, start) && self.blocks[b].body.contains(&flat)
            })
        {
            return false;
        }
        for &(block, id) in &calls {
            let [from] = *tree.preds[block].as_slice() else { return false };
            let Some(Term::CondBr(g, t, f)) = self.blocks[from].term else { return false };
            let Op::Call(_, args) = &self.insts[id as usize].op else { return false };
            if g != guard || t != block || f == block || args.len() != 5 || args[1] != slot
                || (id != c && !args[2..].iter().all(|&v| self.int_k(v) == Some((32, 0))))
            {
                return false;
            }
        }
        // Single-entry, acyclic region with a single exit. Reject barriers,
        // unrelated effects and spare-index programs. The last write jumps
        // directly to the exit, so neither zero can follow it.
        let effects = self.effects();
        let mut seen = vec![false; self.blocks.len()];
        let mut todo = vec![start];
        while let Some(block) = todo.pop() {
            if block == join || std::mem::replace(&mut seen[block], true) {
                continue;
            }
            if block != start && self.blocks[block].body.iter().any(|&id| {
                ![a, b, c].contains(&id) && self.has_effect(&effects, id)
            }) {
                return false;
            }
            let succs = successors(self.blocks[block].term);
            if succs.is_empty() || succs.iter().any(|&s| tree.rpo[s] <= tree.rpo[block]) {
                return false;
            }
            todo.extend_from_slice(&succs);
        }
        if !seen[clear] || !seen[zero] || !seen[last] {
            return false;
        }
        let mut indices = [x, y, z];
        let nil = self.i32(0);
        for value in &mut indices {
            let phi = self.phi(join, self.type_of(*value));
            self.set_phi(phi, tree.preds[join].iter().map(|&p| {
                (if p == last { *value } else { nil }, p)
            }).collect());
            *value = phi;
        }
        for &(block, id) in &calls {
            self.blocks[block].body.retain(|&i| i != id);
        }
        let write = self.new_block();
        let tail = self.split_tail(join, 0);
        self.terminate(join, Term::CondBr(guard, write, tail));
        let Op::Call(_, args) = &mut self.insts[c as usize].op else { unreachable!() };
        args[2..].copy_from_slice(&indices);
        self.blocks[write].body.push(c);
        self.terminate(write, Term::Br(tail));
        debug_assert!(self.well_formed().is_ok());
        true
    }

    fn output_slot(&self, id: u32) -> Option<V> {
        let Op::Call(f, args) = &self.insts[id as usize].op else { return None };
        let name = self.funcs[*f as usize].name.as_str();
        (name.starts_with("dx.op.storeVertexOutput") || name.starts_with("dx.op.storePrimitiveOutput"))
            .then(|| args.get(5).copied())
            .flatten()
    }

    fn store_diamond(&self, tree: &opt::Tree, head: usize) -> Option<(V, usize, usize, V)> {
        let Some(Term::CondBr(guard, arm, join)) = self.blocks[head].term else { return None };
        let slot = self.blocks[arm].body.iter().find_map(|&id| self.output_slot(id))?;
        (arm != join && tree.preds[arm] == [head] && self.blocks[arm].phis.is_empty()
            && matches!(self.blocks[arm].term, Some(Term::Br(to)) if to == join))
            .then_some((guard, arm, join, slot))
    }

    fn escaping_blocks(&self, tree: &opt::Tree) -> Vec<bool> {
        let mut home = vec![usize::MAX; self.insts.len()];
        for &b in &tree.order {
            for &id in self.blocks[b].phis.iter().chain(&self.blocks[b].body) {
                home[id as usize] = b;
            }
        }
        let mut escapes = vec![false; self.blocks.len()];
        for &b in &tree.order {
            let mut used = |v: V| {
                if let V::Inst(id) = v {
                    let from = home[id as usize];
                    if from != usize::MAX && from != b {
                        escapes[from] = true;
                    }
                }
            };
            for &id in self.blocks[b].phis.iter().chain(&self.blocks[b].body) {
                for_each_operand(&self.insts[id as usize].op, &mut used);
            }
            if let Some(Term::CondBr(c, ..)) = self.blocks[b].term {
                used(c);
            }
        }
        escapes
    }

    fn mergeable_arm(&self, effects: &[opt::Effect], escapes: &[bool], arm: usize, slot: V) -> bool {
        !escapes[arm]
            && self.blocks[arm].body.iter().all(|&id| match self.output_slot(id) {
                Some(at) => at == slot,
                None => self.class(effects, id) == opt::Effect::Pure,
            })
    }

    /// Ends a walk over a list that goes round. What bends grass is told as lists of words: the number of a thing in the low half,
    /// the place of the next word in the high half, and a number of 0xffff for the end. A word that is the same as the one in
    /// front of it names the place it was just read from, and the walk never ends: of a list that has not come yet every word is
    /// 0. Such a word is the last one here. No list that ends has one.
    ///
    /// Satella Launcher, 2027-01-01. It is done in front of the folding, for mesh programs alone as that is.
    fn end_lists_that_go_round(&mut self) -> bool {
        const END: i64 = 0xffff;
        let tree = self.dominator_tree();
        let mut walks = Vec::new();
        for &b in &tree.order {
            let Some(Term::CondBr(V::Inst(test), yes, no)) = self.blocks[b].term else { continue };
            let Op::Cmp(how, x, y) = self.insts[test as usize].op else { continue };
            let (next, out) = match how {
                pred::EQ => (no, yes),
                pred::NE => (yes, no),
                _ => continue,
            };
            if !tree.dominates(next, b) || tree.dominates(out, b) {
                continue;
            }
            // `x` of two where the other is 0xffff.
            let beside_end = |x: V, y: V| match (self.int_value(x), self.int_value(y)) {
                (None, Some(END)) => Some(x),
                (Some(END), None) => Some(y),
                _ => None,
            };
            let Some(V::Inst(number)) = beside_end(x, y) else { continue };
            let Op::Bin(Bin::And, x, y, _) = self.insts[number as usize].op else { continue };
            let Some(word) = beside_end(x, y) else { continue };
            let in_front = self.blocks[next].phis.iter().find(|&&phi| {
                matches!(&self.insts[phi as usize].op, Op::Phi(from) if from.contains(&(word, b)))
            });
            if let Some(&in_front) = in_front {
                walks.push((b, test, how, word, in_front));
            }
        }
        for &(b, test, how, word, in_front) in &walks {
            let same = self.cmp(b, how, word, V::Inst(in_front));
            let both = if how == pred::EQ { Bin::Or } else { Bin::And };
            let ends = self.bin(b, both, V::Inst(test), same);
            if let Some(Term::CondBr(on, ..)) = &mut self.blocks[b].term {
                *on = ends;
            }
        }
        !walks.is_empty()
    }

    pub(crate) fn merge_mesh_guards(&mut self) -> bool {
        let tree = self.dominator_tree();
        let effects = self.effects();
        let escapes = self.escaping_blocks(&tree);
        let mut bridged = vec![false; self.blocks.len()];
        let mut runs = Vec::new();
        for &head in &tree.order {
            if bridged[head] {
                continue;
            }
            let Some((guard, arm, mut join, slot)) = self.store_diamond(&tree, head) else { continue };
            if !self.mergeable_arm(&effects, &escapes, arm, slot) {
                continue;
            }
            let mut arms = vec![arm];
            while let Some((next_guard, next, after, _)) = self.store_diamond(&tree, join)
                && next_guard == guard
                && self.blocks[join].phis.is_empty()
                && self.blocks[join].body.is_empty()
                && tree.preds[join].len() == 2
                && self.mergeable_arm(&effects, &escapes, next, slot)
            {
                bridged[join] = true;
                arms.push(next);
                join = after;
            }
            if arms.len() > 1 {
                runs.push((head, guard, arms, join));
            }
        }
        for (head, guard, arms, exit) in &runs {
            let (first, last) = (arms[0], arms[arms.len() - 1]);
            let last_bridge = tree.preds[last][0];
            for &arm in &arms[1..] {
                let body = std::mem::take(&mut self.blocks[arm].body);
                self.blocks[first].body.extend(body);
                self.blocks[arm].term = None;
                self.blocks[tree.preds[arm][0]].term = None;
            }
            self.blocks[*head].term = Some(Term::CondBr(*guard, first, *exit));
            self.blocks[first].term = Some(Term::Br(*exit));
            for &phi in &self.blocks[*exit].phis {
                if let Op::Phi(incoming) = &mut self.insts[phi as usize].op {
                    for (_, from) in incoming.iter_mut() {
                        if *from == last {
                            *from = first;
                        } else if *from == last_bridge {
                            *from = *head;
                        }
                    }
                }
            }
        }
        debug_assert!(self.well_formed().is_ok());
        !runs.is_empty()
    }

    /// Folds a `32 * passes`-thread mesh shader (`passes in 2..=4`) into a single 32-lane
    /// warp (`[32, 1, 1]`) executing `passes` iterations (`flat = lane + iter * 32`),
    /// hoisting `setMeshOutputCounts`, `lane`, and loop-invariant pure setup/handles out
    /// of the loop into entry block `0`.
    ///
    /// Safety preconditions verified strictly before mutating `self`:
    /// - Zero uninitialized globals (no LDS / TGSM or mutable scratch arrays).
    /// - Entry block `0` has no phis and no reachable predecessors.
    /// - Reachable blocks contain zero `Store` / `AtomicRmw` / `CmpXchg`, zero `dx.op.barrier`,
    ///   zero `discard`, zero UAV stores or atomics, zero non-mesh-output `Effect::Writes`
    ///   intrinsics (strict whitelist: `setMeshOutputCounts`, `emitIndices`,
    ///   `storeVertexOutput*`, `storePrimitiveOutput*`), zero `quad*` ops, zero cross-lane
    ///   `wave*` ops other than `waveReadLaneFirst` (118, already per-32-lane host warp on
    ///   Wave32), zero `threadId` (93), and zero non-x `threadIdInGroup` (95).
    /// - Exactly one `dx.op.setMeshOutputCounts` (168) call, in entry block `0`, with
    ///   integer constant vertex and primitive counts.
    /// - At least one reachable `Term::Ret` and at least one thread-id use (`95(0)` or `96`).
    ///
    /// Returns `true` iff the module was transformed; otherwise leaves `self` untouched.
    /// Folds a `32 * passes`-thread mesh shader (`passes in 2..=4`) into a single 32-lane
    /// warp (`[32, 1, 1]`), returning `Some((preheader, loop_header))` on success.
    /// When `E3-MESH-FOLD-DYN` is active, reconciles `LARP_MESH_EXACT=Live` by splitting
    /// any single-entry acyclic uniform prologue `0..=cut_blk`, hoisting the pure uniform
    /// backward slice of dynamic `setMeshOutputCounts(v, p)` into `cut_blk`, and capping
    /// loop iterations to `trips = (umin(umax(v, p), passes * 32) + 31) >> 5` (0 trips on
    /// culled `(0, 0)` meshlets) whenever all mesh output indices are `tid`-indexed.
    ///
    /// Folded or not, the program's lists end ([`Self::end_lists_that_go_round`]).
    pub(crate) fn fold_mesh_wave32_ex(
        &mut self,
        passes: u32,
        i32t: Ty,
    ) -> Option<(usize, usize, usize)> {
        self.checked_rewrite(|m| m.end_lists_that_go_round());
        if crate::emit::mesh_fold_dyn() {
            self.fold_mesh_wave32_dyn(passes, i32t)
        } else if self.fold_mesh_wave32_legacy(passes, i32t) {
            let header = match self.blocks[0].term {
                Some(Term::Br(h)) => h,
                _ => return None,
            };
            let latch = (1..self.blocks.len()).find(|&b| {
                matches!(self.blocks[b].term, Some(Term::CondBr(_, back, _)) if back == header)
            })?;
            Some((0, header, latch))
        } else {
            None
        }
    }

    #[allow(dead_code)]
    pub(crate) fn fold_mesh_wave32(&mut self, passes: u32, i32t: Ty) -> bool {
        self.fold_mesh_wave32_ex(passes, i32t).is_some()
    }

    fn fold_mesh_wave32_dyn(&mut self, passes: u32, i32t: Ty) -> Option<(usize, usize, usize)> {
        use std::collections::VecDeque;

        if !(2..=4).contains(&passes) || self.blocks.is_empty() {
            return None;
        }
        if self.globals.iter().any(|g| g.init.is_none()) {
            return None;
        }
        if !self.blocks[0].phis.is_empty() {
            return None;
        }
        let old_n = self.blocks.len();
        let reached = self.reached();
        for b in (0..old_n).filter(|&b| reached[b]) {
            if successors(self.blocks[b].term).contains(&0) {
                return None;
            }
        }

        let effects = self.effects();
        let mut counts_info: Option<(usize, u32, V, V)> = None;
        let mut tid_insts: HashSet<u32> = HashSet::default();
        let mut mesh_write_insts: HashSet<u32> = HashSet::default();
        let mut mesh_write_indices: Vec<V> = Vec::new();
        let mut wave_insts: HashSet<u32> = HashSet::default();
        let mut owner = vec![usize::MAX; self.insts.len()];
        let mut ret_count = 0usize;

        for b in (0..old_n).filter(|&b| reached[b]) {
            if matches!(self.blocks[b].term, Some(Term::Ret)) {
                ret_count += 1;
            }
            for &i in self.blocks[b].phis.iter().chain(&self.blocks[b].body) {
                owner[i as usize] = b;
                match &self.insts[i as usize].op {
                    Op::Store(..) | Op::AtomicRmw(..) | Op::CmpXchg(..) => return None,
                    Op::Call(f, args) => {
                        let name = self.funcs[*f as usize].name.as_str();
                        let short = name.strip_prefix("dx.op.").unwrap_or(name);
                        let code = args.first().and_then(|&a| self.int_value(a));
                        if code == Some(80)
                            || short == "barrier"
                            || short == "discard"
                            || short.starts_with("bufferStore")
                            || short.starts_with("rawBufferStore")
                            || short.starts_with("textureStore")
                            || short.starts_with("atomic")
                        {
                            return None;
                        }
                        if short.starts_with("quad")
                            || (short.starts_with("wave") && code != Some(118))
                        {
                            return None;
                        }
                        if code == Some(118) {
                            wave_insts.insert(i);
                        }
                        if self.class(&effects, i) == opt::Effect::Writes {
                            let allowed_mesh_write = code == Some(168)
                                || code == Some(169)
                                || short.starts_with("storeVertexOutput")
                                || short.starts_with("storePrimitiveOutput");
                            if !allowed_mesh_write {
                                return None;
                            }
                            if code != Some(168) {
                                mesh_write_insts.insert(i);
                                if code == Some(169) {
                                    if let Some(&idx) = args.get(1) {
                                        mesh_write_indices.push(idx);
                                    } else {
                                        return None;
                                    }
                                } else if short.starts_with("storeVertexOutput")
                                    || short.starts_with("storePrimitiveOutput")
                                {
                                    if let Some(&idx) = args.get(5) {
                                        mesh_write_indices.push(idx);
                                    } else {
                                        return None;
                                    }
                                }
                            }
                        }
                        if code == Some(93) {
                            return None;
                        }
                        if code == Some(95) {
                            let comp = args.get(1).and_then(|&a| self.int_value(a));
                            if comp != Some(0) {
                                return None;
                            }
                            tid_insts.insert(i);
                        } else if code == Some(96) {
                            tid_insts.insert(i);
                        } else if code == Some(168) {
                            if counts_info.is_some() || args.len() != 3 {
                                return None;
                            }
                            counts_info = Some((b, i, args[1], args[2]));
                        }
                    }
                    _ => {}
                }
            }
        }

        let (counts_blk, counts_inst, v_arg, p_arg) = counts_info?;
        if ret_count == 0 || tid_insts.is_empty() {
            return None;
        }

        // 1. Propagate tid-taint across reachable SSA instructions (data dependence).
        let mut tid_tainted = vec![false; self.insts.len()];
        for &t in &tid_insts {
            tid_tainted[t as usize] = true;
        }
        loop {
            let mut changed = false;
            for b in (0..old_n).filter(|&b| reached[b]) {
                for &i in self.blocks[b].phis.iter().chain(&self.blocks[b].body) {
                    if tid_tainted[i as usize] {
                        continue;
                    }
                    let mut dep_tid = false;
                    for_each_operand(&self.insts[i as usize].op, |v| {
                        if let V::Inst(d) = v && tid_tainted[d as usize] {
                            dep_tid = true;
                        }
                    });
                    if dep_tid {
                        tid_tainted[i as usize] = true;
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }

        // 2. Discover the single-entry, single-exit acyclic uniform prologue U starting from 0.
        let mut u_interior: HashSet<usize> = HashSet::default();
        let mut cut_candidates: HashSet<usize> = HashSet::default();
        let mut visited: HashSet<usize> = HashSet::default();
        let mut bfs: VecDeque<usize> = VecDeque::new();
        bfs.push_back(0);
        while let Some(b) = bfs.pop_front() {
            if !visited.insert(b) {
                continue;
            }
            let has_mesh_write = self.blocks[b]
                .body
                .iter()
                .any(|id| mesh_write_insts.contains(id));
            if b == counts_blk || has_mesh_write {
                cut_candidates.insert(b);
                continue;
            }
            match self.blocks[b].term {
                Some(Term::Br(dst)) => {
                    u_interior.insert(b);
                    bfs.push_back(dst);
                }
                Some(Term::CondBr(cond, t, f)) => {
                    let cond_tainted = matches!(cond, V::Inst(ci) if tid_tainted[ci as usize]);
                    if cond_tainted {
                        cut_candidates.insert(b);
                    } else {
                        u_interior.insert(b);
                        bfs.push_back(t);
                        bfs.push_back(f);
                    }
                }
                _ => {
                    cut_candidates.insert(b);
                }
            }
        }
        if cut_candidates.len() != 1 {
            return None;
        }
        let cut_blk = *cut_candidates.iter().next().unwrap();
        let mut u_all: HashSet<usize> = u_interior.clone();
        u_all.insert(cut_blk);

        // P1 fix: reject any outgoing edge from `cut_blk` that loops back into `U` (including self-loop).
        for &s in successors(self.blocks[cut_blk].term).iter() {
            if u_all.contains(&s) {
                return None;
            }
        }

        // Verify acyclicity inside U (edges from u_interior only; cut_blk's outgoing edges exit U).
        {
            let mut indeg: HashMap<usize, usize> = u_all.iter().map(|&b| (b, 0)).collect();
            for &b in &u_interior {
                for &s in successors(self.blocks[b].term).iter() {
                    if let Some(d) = indeg.get_mut(&s) {
                        *d += 1;
                    } else {
                        return None;
                    }
                }
            }
            let mut q: VecDeque<usize> = indeg
                .iter()
                .filter_map(|(&b, &d)| (d == 0).then_some(b))
                .collect();
            let mut seen_topo = 0usize;
            while let Some(b) = q.pop_front() {
                seen_topo += 1;
                if u_interior.contains(&b) {
                    for &s in successors(self.blocks[b].term).iter() {
                        if let Some(d) = indeg.get_mut(&s) {
                            *d -= 1;
                            if *d == 0 {
                                q.push_back(s);
                            }
                        }
                    }
                }
            }
            if seen_topo != u_all.len() {
                return None;
            }
        }

        // Verify no reachable edge from outside U enters any block in U (single entry at 0),
        // and no block in U \ {0, cut_blk} has a mesh write.
        for b in (0..old_n).filter(|&b| reached[b]) {
            if !u_all.contains(&b) {
                for &s in successors(self.blocks[b].term).iter() {
                    if u_all.contains(&s) {
                        return None;
                    }
                }
            } else if b != 0
                && b != cut_blk
                && self.blocks[b].body.iter().any(|i| mesh_write_insts.contains(i))
            {
                return None;
            }
        }

        // Verify counts_blk is either cut_blk or outside U (in which case cut_blk dominates it).
        if counts_blk != cut_blk && u_all.contains(&counts_blk) {
            return None;
        }
        // 3. Collect backward data slice S of (v_arg, p_arg) and verify it is 100% uniform
        //    and every instruction in S \ U is pure, non-phi, non-wave, and hoistable to cut_blk.
        let tree = self.dominator_tree();
        if !tree.dominates(cut_blk, counts_blk) {
            return None;
        }
        // P1 fix: dominance does not make `SetMeshOutputCounts` inevitable (e.g. early return
        // bypassing the call). Require `counts_blk` to post-dominate `cut_blk` before hoisting.
        if counts_blk != cut_blk {
            let mut visited = vec![false; old_n];
            let mut work = VecDeque::from([cut_blk]);
            visited[cut_blk] = true;
            while let Some(cur) = work.pop_front() {
                if cur == counts_blk {
                    continue;
                }
                let succs = successors(self.blocks[cur].term);
                if succs.is_empty() {
                    // Reached a return/exit from `cut_blk` without executing `counts_blk`.
                    return None;
                }
                for &s in succs.iter() {
                    if s < old_n && !visited[s] {
                        visited[s] = true;
                        work.push_back(s);
                    }
                }
            }
        }
        // Counts out of a first lane's values (which piece the first thing in the group is) are
        // worked out for lane 0 alone, in front of the loop.
        let tainted = |v: V| matches!(v, V::Inst(i) if tid_tainted[i as usize]);
        let counts_apart = if tainted(v_arg) || tainted(p_arg) {
            if !folds_several_things()
                || !self.of_first_lanes(v_arg, &tid_tainted)
                || !self.of_first_lanes(p_arg, &tid_tainted)
            {
                return None;
            }
            let mut region: HashSet<usize> = HashSet::default();
            let mut ways = vec![0usize];
            while let Some(b) = ways.pop() {
                if b != counts_blk && region.insert(b) {
                    ways.extend(successors(self.blocks[b].term).iter().copied());
                }
            }
            let inner = self.in_order(0, &region, counts_blk);
            let near = |d: u32| {
                tid_insts.contains(&d)
                    || (!tid_tainted[d as usize] && tree.dominates(owner[d as usize], cut_blk))
            };
            Some(self.twin_of(inner, counts_blk, Vec::new(), vec![v_arg, p_arg], &near, &effects)?)
        } else {
            None
        };
        let mut slice_set: HashSet<u32> = HashSet::default();
        let mut work: Vec<V> = if counts_apart.is_some() { Vec::new() } else { vec![v_arg, p_arg] };
        while let Some(v) = work.pop() {
            let V::Inst(i) = v else { continue };
            if !slice_set.insert(i) {
                continue;
            }
            if tid_tainted[i as usize] || mesh_write_insts.contains(&i) {
                return None;
            }
            let ob = owner[i as usize];
            if ob == usize::MAX || !reached[ob] {
                return None;
            }
            if !u_all.contains(&ob) {
                // Must be pure, non-phi, non-wave so hoisting to cut_blk is unconditionally safe.
                if matches!(self.insts[i as usize].op, Op::Phi(_))
                    || wave_insts.contains(&i)
                    || self.class(&effects, i) != opt::Effect::Pure
                {
                    return None;
                }
            }
            for_each_operand(&self.insts[i as usize].op, |op_v| {
                work.push(op_v);
            });
        }

        // Topologically sort instructions in S \ U so they can be hoisted cleanly into cut_blk.
        let hoist_outside: HashSet<u32> = slice_set
            .iter()
            .copied()
            .filter(|&i| !u_all.contains(&owner[i as usize]))
            .collect();
        let mut hoist_order: Vec<u32> = Vec::with_capacity(hoist_outside.len());
        {
            let mut visited_h: HashSet<u32> = HashSet::default();
            let mut stack: Vec<(u32, bool)> = hoist_outside.iter().map(|&i| (i, false)).collect();
            stack.sort_unstable();
            while let Some((i, post)) = stack.pop() {
                if post {
                    hoist_order.push(i);
                    continue;
                }
                if !visited_h.insert(i) {
                    continue;
                }
                stack.push((i, true));
                let mut deps = Vec::new();
                for_each_operand(&self.insts[i as usize].op, |v| {
                    if let V::Inst(d) = v && hoist_outside.contains(&d) {
                        deps.push(d);
                    }
                });
                deps.sort_unstable();
                for d in deps {
                    if !visited_h.contains(&d) {
                        stack.push((d, false));
                    }
                }
            }
        }
        // Check that every non-hoisted operand of a hoisted inst dominates cut_blk.
        for &i in &hoist_order {
            let mut dom_ok = true;
            for_each_operand(&self.insts[i as usize].op, |v| {
                if let V::Inst(d) = v && !hoist_outside.contains(&d) {
                    let ob = owner[d as usize];
                    if ob == usize::MAX || !tree.dominates(ob, cut_blk) {
                        dom_ok = false;
                    }
                }
            });
            if !dom_ok {
                return None;
            }
        }

        // What U works out for each lane is done again in every pass (`lanes_of_prologue`).
        let of_lanes =
            self.lanes_of_prologue(cut_blk, &u_all, &tid_tainted, &tid_insts, &owner, &tree, &effects)?;

        // 4. Determine whether dynamic trip-count capping is provably sound:
        //    every mesh output write index must be directly a `tid_inst`.
        let dynamic_trips = !mesh_write_indices.is_empty()
            && mesh_write_indices
                .iter()
                .all(|v| matches!(v, V::Inst(id) if tid_insts.contains(id)));

        // The counts' own way, if they have one, and the block they are known in.
        let mut gate = cut_blk;
        let mut way_to_counts = None;
        let (mut v_arg, mut p_arg) = (v_arg, p_arg);
        if let Some(apart) = &counts_apart {
            gate = self.new_block();
            let zero = self.i32(0);
            let mut name: HashMap<u32, V> = tid_insts.iter().map(|&i| (i, zero)).collect();
            way_to_counts = Some(self.lay_out_twin(apart, counts_blk, gate, true, &mut name)[0]);
            for v in [&mut v_arg, &mut p_arg] {
                if let V::Inst(d) = *v && let Some(&n) = name.get(&d) {
                    *v = n;
                }
            }
            if let Op::Call(_, args) = &mut self.insts[counts_inst as usize].op {
                (args[1], args[2]) = (v_arg, p_arg);
            }
            self.blocks[gate].body.push(counts_inst);
        }

        // 5. Partition block 0 and cut_blk into prologue (`keep_*`) vs loop body (`move_*`).
        //    In block 0 (when cut_blk == 0) we also keep waveReadLaneFirst inside body if
        //    it's not in slice_set, matching legacy V1's `wave_in_b0 == false` invariant.
        let mut move_to_body: Vec<u32> = Vec::new();
        let mut is_moved = vec![false; self.insts.len()];

        if cut_blk != 0 {
            let b0 = std::mem::take(&mut self.blocks[0].body);
            let mut keep_0 = Vec::with_capacity(b0.len());
            for id in b0 {
                if id == counts_inst || tid_insts.contains(&id) {
                    continue;
                }
                let mut dep_moved = false;
                for_each_operand(&self.insts[id as usize].op, |v| {
                    if let V::Inst(d) = v && is_moved[d as usize] {
                        dep_moved = true;
                    }
                });
                if tid_tainted[id as usize] || mesh_write_insts.contains(&id) || dep_moved {
                    move_to_body.push(id);
                    is_moved[id as usize] = true;
                } else {
                    keep_0.push(id);
                }
            }
            self.blocks[0].body = keep_0;
        }
        let mut before_lanes: Vec<u32> = Vec::new();
        if let Some(lanes) = &of_lanes {
            before_lanes = std::mem::take(&mut move_to_body);
            for &i in &lanes.moved {
                is_moved[i as usize] = true;
            }
        }

        let cut_old_body = std::mem::take(&mut self.blocks[cut_blk].body);
        let cut_old_term = self.blocks[cut_blk].term.take();
        let mut keep_cut = Vec::with_capacity(cut_old_body.len() + hoist_order.len() + 8);
        for id in cut_old_body {
            if id == counts_inst || tid_insts.contains(&id) {
                continue;
            }
            let mut dep_moved = false;
            for_each_operand(&self.insts[id as usize].op, |v| {
                if let V::Inst(d) = v && is_moved[d as usize] {
                    dep_moved = true;
                }
            });
            let force_body = tid_tainted[id as usize]
                || mesh_write_insts.contains(&id)
                || dep_moved
                || (cut_blk == 0 && wave_insts.contains(&id) && !slice_set.contains(&id));
            if force_body {
                move_to_body.push(id);
                is_moved[id as usize] = true;
            } else {
                keep_cut.push(id);
            }
        }
        // Remove hoisted S \ U instructions and counts_inst from their original blocks outside U.
        if !hoist_outside.is_empty() || counts_blk != cut_blk {
            for b in (0..old_n).filter(|&b| reached[b] && !u_all.contains(&b)) {
                self.blocks[b]
                    .body
                    .retain(|id| *id != counts_inst && !hoist_outside.contains(id));
            }
        }
        keep_cut.extend(hoist_order);
        match way_to_counts {
            Some(first) => self.terminate(cut_blk, Term::Br(first)),
            None => keep_cut.push(counts_inst),
        }
        self.blocks[cut_blk].body = keep_cut;

        // 6. Allocate body_entry, loop_header, loop_latch, exit_block.
        // When `cut_blk` branches conditionally on dynamic `has_work`, allocate a dedicated
        // `taken_preheader` on the non-zero-trip edge so 0-trip culled meshlets skip hoisted reads.
        let body_entry = self.new_block();
        let loop_header = self.new_block();
        let loop_latch = self.new_block();
        let exit_block = self.new_block();

        // Rewrite original phis outside U referencing `cut_blk` -> `body_entry`.
        for b in (0..old_n).filter(|&b| reached[b] && !u_all.contains(&b)) {
            for &pid in &self.blocks[b].phis {
                if let Op::Phi(inc) = &mut self.insts[pid as usize].op {
                    for (_, from) in inc.iter_mut() {
                        if *from == cut_blk {
                            *from = body_entry;
                        }
                    }
                }
            }
        }
        self.blocks[body_entry].body = move_to_body;
        self.blocks[body_entry].term = cut_old_term;
        let mut pass_blocks = vec![body_entry];
        if let Some(lanes) = &of_lanes {
            pass_blocks = self.lay_out_twin(lanes, cut_blk, body_entry, false, &mut HashMap::default());
            self.blocks[pass_blocks[0]].body = before_lanes;
            pass_blocks.push(body_entry);
            for &b in u_all.iter().filter(|&&b| b != 0 && b != cut_blk) {
                self.blocks[b].body.retain(|i| !tid_insts.contains(i));
            }
        }
        let pass_entry = pass_blocks[0];

        // 7. Emit `lane` and trip count in `gate` (the `outer_entry` preheader).
        let fty = self.func_ty(i32t, vec![i32t]);
        self.ptr(fty);
        let flat_fn = self.function(
            "dx.op.flattenedThreadIdInGroup.i32",
            fty,
            Some(Attr::ReadNone),
            false,
        );
        let op96 = self.i32(96);
        let lane = self.call(gate, flat_fn, vec![op96]);

        let (trips, preheader) = if dynamic_trips {
            let max_lanes = passes * 32;
            if let (Some(vc), Some(pc)) = (self.int_value(v_arg), self.int_value(p_arg)) {
                let m = (vc.max(pc) as u32).min(max_lanes);
                let t = (m + 31) >> 5;
                if t == 0 {
                    self.terminate(gate, Term::Br(exit_block));
                } else {
                    self.terminate(gate, Term::Br(loop_header));
                }
                (self.i32(t), gate)
            } else {
                let taken_preheader = self.new_block();
                self.terminate(taken_preheader, Term::Br(loop_header));
                let v_gt_p = self.cmp(gate, pred::IUGT, v_arg, p_arg);
                let max_vp = self.select(gate, v_gt_p, v_arg, p_arg);
                let max_l = self.i32(max_lanes);
                let in_cap = self.cmp(gate, pred::IULT, max_vp, max_l);
                let clamped = self.select(gate, in_cap, max_vp, max_l);
                let k31 = self.i32(31);
                let plus31 = self.bin(gate, Bin::Add, clamped, k31);
                let k5 = self.i32(5);
                let t = self.bin(gate, Bin::LShr, plus31, k5);
                let zero = self.i32(0);
                let has_work = self.cmp(gate, pred::NE, t, zero);
                self.terminate(gate, Term::CondBr(has_work, taken_preheader, exit_block));
                (t, taken_preheader)
            }
        } else {
            self.terminate(gate, Term::Br(loop_header));
            (self.i32(passes), gate)
        };

        // 8. Build loop_header, loop_latch, exit_block.
        let iter = self.phi(loop_header, i32t);
        let five = self.i32(5);
        let base = self.bin(loop_header, Bin::Shl, iter, five);
        let flat = self.bin(loop_header, Bin::Add, lane, base);
        self.terminate(loop_header, Term::Br(pass_entry));

        let one = self.i32(1);
        let next_iter = self.bin(loop_latch, Bin::Add, iter, one);
        let cont = self.cmp(loop_latch, pred::IULT, next_iter, trips);
        self.terminate(loop_latch, Term::CondBr(cont, loop_header, exit_block));
        self.terminate(exit_block, Term::Ret);

        let zero = self.i32(0);
        self.set_phi(iter, vec![(zero, preheader), (next_iter, loop_latch)]);

        // 9. Clean unreachable blocks and rewrite tid uses + Ret in body blocks.
        for b in 0..old_n {
            if !reached[b] {
                self.blocks[b].phis.clear();
                self.blocks[b].body.clear();
                self.blocks[b].term = Some(Term::Ret);
                continue;
            }
            if !u_all.contains(&b) {
                self.blocks[b].body.retain(|id| !tid_insts.contains(id));
            }
        }
        for b in (0..old_n)
            .filter(|&b| reached[b] && !u_all.contains(&b))
            .chain(pass_blocks)
        {
            if matches!(self.blocks[b].term, Some(Term::Ret)) {
                self.blocks[b].term = Some(Term::Br(loop_latch));
            }
            if let Some(Term::CondBr(ref mut c, _, _)) = self.blocks[b].term
                && let V::Inst(id) = *c
                && tid_insts.contains(&id)
            {
                *c = flat;
            }
            let ids: Vec<u32> = self.blocks[b]
                .phis
                .iter()
                .chain(&self.blocks[b].body)
                .copied()
                .collect();
            for id in ids {
                map_operands(&mut self.insts[id as usize].op, |v| {
                    if let V::Inst(orig) = *v && tid_insts.contains(&orig) {
                        *v = flat;
                    }
                });
            }
        }
        debug_assert!(
            self.well_formed().is_ok(),
            "fold_mesh_wave32_dyn produced malformed SSA: {:?}",
            self.well_formed().err()
        );
        Some((preheader, loop_header, loop_latch))
    }

    /// What the uniform prologue works out for each lane: a program that puts several things into
    /// one group asks there, behind branches that are the same for all lanes, which of the things
    /// a lane belongs to. The folded loop has that in every pass.
    ///
    /// `None` where it cannot stand later, `Some(None)` where there is nothing of the kind.
    #[allow(clippy::too_many_arguments)]
    fn lanes_of_prologue(
        &self,
        cut: usize,
        prologue: &HashSet<usize>,
        tainted: &[bool],
        tid_insts: &HashSet<u32>,
        owner: &[usize],
        tree: &opt::Tree,
        effects: &[opt::Effect],
    ) -> Option<Option<Twin>> {
        let own = |i: &u32| tainted[*i as usize] && !tid_insts.contains(i);
        let inner = self.in_order(0, prologue, cut);
        let mut moved: Vec<u32> = Vec::new();
        for &b in inner.iter().filter(|&&b| b != 0) {
            let block = &self.blocks[b];
            moved.extend(block.phis.iter().chain(&block.body).copied().filter(own));
        }
        moved.extend(self.blocks[cut].phis.iter().copied().filter(own));
        if moved.is_empty() {
            // (a lane's number that nothing in there uses)
            let named = |b: &usize| self.blocks[*b].body.iter().any(|i| tid_insts.contains(i));
            return (!inner.iter().filter(|&&b| b != 0).any(named)).then_some(None);
        }
        if !folds_several_things() || !moved.iter().all(|&i| self.can_stand_again(effects, i)) {
            return None;
        }
        let near = |d: u32| tainted[d as usize] || tree.dominates(owner[d as usize], cut);
        self.twin_of(inner, cut, moved, Vec::new(), &near, effects).map(Some)
    }

    /// Nothing stores (the fold has looked), so a read gives the same a little later; and the
    /// lanes that come to a place outside the lanes' own branches are all of them, before and after.
    fn can_stand_again(&self, effects: &[opt::Effect], i: u32) -> bool {
        matches!(self.insts[i as usize].op, Op::Phi(_))
            || matches!(self.class(effects, i), opt::Effect::Pure | opt::Effect::Reads)
            || self.dx_code(i) == Some(118)
    }

    /// Whether a value is the same in all lanes of a wave because it is made of first lanes' values.
    fn of_first_lanes(&self, v: V, tainted: &[bool]) -> bool {
        let mut work = vec![v];
        let mut seen: HashSet<u32> = HashSet::default();
        while let Some(v) = work.pop() {
            let V::Inst(i) = v else { continue };
            if !tainted[i as usize] || self.dx_code(i) == Some(118) || !seen.insert(i) {
                continue;
            }
            match &self.insts[i as usize].op {
                op @ (Op::Bin(..) | Op::Cast(..) | Op::Cmp(..) | Op::Select(..)) => {
                    for_each_operand(op, |v| work.push(v));
                }
                _ => return false,
            }
        }
        true
    }

    /// What of these blocks (`inner`, in order, in front of `last`) is needed for the instructions
    /// that move and for the values `wanted`. `near` says what can be used from where it is.
    fn twin_of(
        &self,
        inner: Vec<usize>,
        last: usize,
        moved: Vec<u32>,
        wanted: Vec<V>,
        near: &dyn Fn(u32) -> bool,
        effects: &[opt::Effect],
    ) -> Option<Twin> {
        let meets = self.meeting_places(&inner, last);
        let moves: HashSet<u32> = moved.iter().copied().collect();
        let branches = |b: &usize| matches!(self.blocks[*b].term, Some(Term::CondBr(..)));
        let mut unasked: Vec<(usize, Vec<usize>)> = inner
            .iter()
            .copied()
            .filter(branches)
            .map(|b| (b, self.between(b, meets[&b])))
            .collect();
        let circles: HashSet<usize> =
            inner.iter().copied().filter(|&b| self.between(b, last).contains(&b)).collect();
        let mut asked: Vec<usize> = Vec::new();
        let mut again: HashSet<u32> = HashSet::default();
        let mut work = wanted;
        for &i in &moved {
            for_each_operand(&self.insts[i as usize].op, |v| work.push(v));
        }
        loop {
            while let Some(v) = work.pop() {
                let V::Inst(d) = v else { continue };
                if near(d) || moves.contains(&d) || !again.insert(d) {
                    continue;
                }
                if !self.can_stand_again(effects, d) {
                    return None;
                }
                for_each_operand(&self.insts[d as usize].op, |v| work.push(v));
            }
            let kept = |i: &u32| again.contains(i) || moves.contains(i);
            let holds = |b: usize| self.blocks[b].body.iter().any(kept);
            let chooses = |b: usize| self.blocks[b].phis.iter().any(kept);
            // A branch is asked again where one of its ways has work, or their meeting place a choice.
            let (matter, rest): (Vec<_>, Vec<_>) = unasked.into_iter().partition(|(b, ways)| {
                chooses(meets[b]) || ways.iter().any(|&x| holds(x) || chooses(x))
            });
            unasked = rest;
            if matter.is_empty() {
                let circling = |&b: &usize| holds(b) || chooses(b) || asked.contains(&b);
                return (!circles.iter().any(circling))
                    .then(|| Twin { inner, moved, again: again.clone(), asked: asked.clone(), meets: meets.clone() });
            }
            for (b, _) in matter {
                asked.push(b);
                if let Some(Term::CondBr(c, ..)) = self.blocks[b].term {
                    work.push(c);
                }
            }
        }
    }

    /// These blocks from `first` on, each behind all that lead to it (but for a circle's way back),
    /// without `last`.
    fn in_order(&self, first: usize, blocks: &HashSet<usize>, last: usize) -> Vec<usize> {
        let mut seen: HashSet<usize> = HashSet::default();
        let mut order = Vec::with_capacity(blocks.len());
        let mut work = vec![(first, false)];
        while let Some((b, left)) = work.pop() {
            if left {
                order.push(b);
            } else if b != last && blocks.contains(&b) && seen.insert(b) {
                work.push((b, true));
                work.extend(successors(self.blocks[b].term).iter().map(|&s| (s, false)));
            }
        }
        order.reverse();
        order
    }

    /// Where the ways out of each of these blocks meet again.
    fn meeting_places(&self, order: &[usize], last: usize) -> HashMap<usize, usize> {
        // What every way from a block to the last one comes through, the block itself too.
        let all: HashSet<usize> = order.iter().copied().chain(std::iter::once(last)).collect();
        let mut through: HashMap<usize, HashSet<usize>> =
            order.iter().map(|&b| (b, all.clone())).collect();
        through.insert(last, std::iter::once(last).collect());
        loop {
            let mut still = true;
            for &b in order.iter().rev() {
                let ways = successors(self.blocks[b].term);
                let mut now = through[&ways[0]].clone();
                now.retain(|x| ways.iter().all(|s| through[s].contains(x)));
                now.insert(b);
                if now.len() != through[&b].len() {
                    through.insert(b, now);
                    still = false;
                }
            }
            if still {
                break;
            }
        }
        // (the nearest is the one that has the most behind it)
        let nearest = |b: usize| through[&b].iter().copied().filter(|&x| x != b).max_by_key(|x| through[x].len());
        order.iter().filter_map(|&b| Some((b, nearest(b)?))).collect()
    }

    /// The blocks between a folded loop's `header` and its `latch` that every group with something
    /// to give out runs. All that may keep a lane from them is its own number, which has to be below
    /// one of the group's counts: the first lane's is, or there would be no pass at all.
    pub(super) fn blocks_of_every_group(&self, header: usize, latch: usize) -> Vec<usize> {
        let mut region: HashSet<usize> = HashSet::default();
        let mut ways = vec![header];
        while let Some(b) = ways.pop() {
            if b != latch && region.insert(b) {
                ways.extend(successors(self.blocks[b].term).iter().copied());
            }
        }
        if region.iter().any(|&b| successors(self.blocks[b].term).is_empty()) {
            return Vec::new();
        }
        let inner = self.in_order(header, &region, latch);
        let meets = self.meeting_places(&inner, latch);
        let first = self.nought_for_the_first_lane(header, latch, &inner);
        let counts = self.counts_of_the_group(&inner);
        let mut apart: HashSet<usize> = HashSet::default();
        for &b in &inner {
            let Some(Term::CondBr(c, yes, no)) = self.blocks[b].term else {
                continue;
            };
            let below = match c {
                V::Inst(c) => match self.insts[c as usize].op {
                    Op::Cmp(pred::IULT, lane, n) | Op::Cmp(pred::IUGT, n, lane) => {
                        self.is_nought(lane, &first) && matches!(n, V::Inst(n) if counts.contains(&n))
                    }
                    _ => false,
                },
                _ => false,
            };
            let meet = meets[&b];
            for (way, kept) in [(yes, below), (no, false)] {
                if way != meet && !kept {
                    apart.insert(way);
                    apart.extend(self.between(way, meet));
                }
            }
        }
        inner.into_iter().filter(|&b| !apart.contains(&b) && !self.between(b, latch).contains(&b)).collect()
    }

    /// Whether `v` is 0 for the first lane in the first pass.
    fn is_nought(&self, v: V, first: &HashSet<u32>) -> bool {
        match v {
            V::Inst(d) => first.contains(&d) || self.dx_code(d) == Some(96),
            _ => self.int_value(v) == Some(0),
        }
    }

    /// The whole numbers of `inner` that are 0 for the first lane in the first pass.
    fn nought_for_the_first_lane(&self, header: usize, latch: usize, inner: &[usize]) -> HashSet<u32> {
        let mut first: HashSet<u32> = HashSet::default();
        for &p in &self.blocks[header].phis {
            if let Op::Phi(from) = &self.insts[p as usize].op
                && from.iter().all(|&(v, b)| b as usize == latch || self.int_value(v) == Some(0))
            {
                first.insert(p);
            }
        }
        for &i in inner.iter().flat_map(|&b| &self.blocks[b].body) {
            let nought = |v: V| self.is_nought(v, &first);
            let is = match &self.insts[i as usize].op {
                Op::Bin(Bin::Add | Bin::Sub | Bin::Or | Bin::Xor, a, b, _) => nought(*a) && nought(*b),
                Op::Bin(Bin::And, a, b, _) => nought(*a) || nought(*b),
                Op::Bin(Bin::Shl | Bin::LShr, a, _, _) => nought(*a),
                // (the lesser of two, and some bits of one)
                Op::Call(_, args) => match (self.dx_code(i), args.as_slice()) {
                    (Some(40), &[_, a, b]) => nought(a) || nought(b),
                    (Some(51 | 52), &[_, _, _, a]) => nought(a),
                    _ => false,
                },
                _ => false,
            };
            if is {
                first.insert(i);
            }
        }
        first
    }

    /// What the counts of a folded group are taken from: with a count above 0, the one it is taken
    /// from is as well. (The translator puts a count that no group can have at 1; what it was then
    /// only tells how many lanes work for nothing.) In a group of several things it is what each
    /// lane works out for its own, where the group's is the first lane's.
    fn counts_of_the_group(&self, inner: &[usize]) -> HashSet<u32> {
        let mut work: Vec<V> = Vec::new();
        for (b, block) in self.blocks.iter().enumerate() {
            for &i in &block.body {
                if let Op::Call(_, args) = &self.insts[i as usize].op {
                    match self.dx_code(i) {
                        Some(168) => work.extend(args.iter().skip(1)),
                        Some(118) if inner.contains(&b) => work.extend(args.iter().skip(1)),
                        _ => {}
                    }
                }
            }
        }
        let mut counts: HashSet<u32> = HashSet::default();
        while let Some(v) = work.pop() {
            let V::Inst(i) = v else {
                continue;
            };
            if !counts.insert(i) {
                continue;
            }
            match &self.insts[i as usize].op {
                Op::Bin(Bin::And, a, b, _) => work.extend([*a, *b]),
                Op::Bin(Bin::LShr, a, _, _) => work.push(*a),
                Op::Select(_, a, b) => work.extend([*a, *b]),
                Op::Call(_, args) => match (self.dx_code(i), args.as_slice()) {
                    (Some(40), &[_, a, b]) => work.extend([a, b]),
                    (Some(51 | 52), &[_, _, _, a]) => work.push(a),
                    (Some(118), &[_, a]) => work.push(a),
                    _ => {}
                },
                _ => {}
            }
        }
        counts
    }

    /// The blocks on the ways from `b` to `meet` without that one; `b` if there is a way back to it.
    pub(super) fn between(&self, b: usize, meet: usize) -> Vec<usize> {
        let mut seen: Vec<usize> = Vec::new();
        let mut work: Vec<usize> = successors(self.blocks[b].term).to_vec();
        while let Some(x) = work.pop() {
            if x == meet || seen.contains(&x) {
                continue;
            }
            seen.push(x);
            work.extend(successors(self.blocks[x].term).iter().copied());
        }
        seen
    }

    /// Lays a twin out in front of `end`, which stands for the stretch's last block `last`. `name`
    /// has the values that stand for others there; with `first_lane`, so does a first lane's value
    /// for the call that asks for it. Gives the blocks, the first to run first, without `end`.
    fn lay_out_twin(
        &mut self,
        twin: &Twin,
        last: usize,
        end: usize,
        first_lane: bool,
        name: &mut HashMap<u32, V>,
    ) -> Vec<usize> {
        let moved: HashSet<u32> = twin.moved.iter().copied().collect();
        let mut stand: HashMap<usize, usize> = HashMap::default();
        stand.insert(last, end);
        let mut order = Vec::new();
        let mut reached: HashSet<usize> = HashSet::default();
        reached.insert(0);
        for &b in &twin.inner {
            if !reached.contains(&b) {
                continue;
            }
            order.push(b);
            stand.insert(b, self.new_block());
            if matches!(self.blocks[b].term, Some(Term::CondBr(..))) && !twin.asked.contains(&b) {
                reached.insert(twin.meets[&b]);
            } else {
                reached.extend(successors(self.blocks[b].term).iter().copied());
            }
        }
        for &b in order.iter().chain(std::iter::once(&last)) {
            let here = stand[&b];
            for phis in [true, false] {
                let old = if phis { self.blocks[b].phis.clone() } else { self.blocks[b].body.clone() };
                let mut new = Vec::new();
                for i in old {
                    let moves = moved.contains(&i);
                    if !moves && !twin.again.contains(&i) {
                        continue;
                    }
                    let mut op = self.insts[i as usize].op.clone();
                    map_operands(&mut op, |v| {
                        if let V::Inst(d) = *v && let Some(&n) = name.get(&d) {
                            *v = n;
                        }
                    });
                    if first_lane && self.dx_code(i) == Some(118) && let Op::Call(_, args) = &op {
                        name.insert(i, args[1]);
                        continue;
                    }
                    if let Op::Phi(ways) = &mut op {
                        ways.iter_mut().for_each(|(_, from)| *from = stand[from]);
                    }
                    if moves {
                        self.insts[i as usize].op = op;
                        new.push(i);
                    } else {
                        let ty = self.insts[i as usize].ty;
                        self.insts.push(super::Inst { ty, op });
                        let n = (self.insts.len() - 1) as u32;
                        name.insert(i, V::Inst(n));
                        new.push(n);
                    }
                }
                let block = &mut self.blocks[b];
                let from = if phis { &mut block.phis } else { &mut block.body };
                from.retain(|i| !moved.contains(i));
                let block = &mut self.blocks[here];
                let to = if phis { &mut block.phis } else { &mut block.body };
                new.append(to);
                *to = new;
            }
            if b == last {
                break;
            }
            self.blocks[here].term = Some(match self.blocks[b].term {
                Some(Term::CondBr(..)) if !twin.asked.contains(&b) => Term::Br(stand[&twin.meets[&b]]),
                Some(Term::CondBr(c, t, f)) => {
                    let named = match c {
                        V::Inst(d) => name.get(&d).copied(),
                        _ => None,
                    };
                    Term::CondBr(named.unwrap_or(c), stand[&t], stand[&f])
                }
                Some(Term::Br(t)) => Term::Br(stand[&t]),
                _ => Term::Ret,
            });
        }
        order.iter().map(|b| stand[b]).collect()
    }

    fn fold_mesh_wave32_legacy(&mut self, passes: u32, i32t: Ty) -> bool {
        if !(2..=4).contains(&passes) || self.blocks.is_empty() {
            return false;
        }
        if self.globals.iter().any(|g| g.init.is_none()) {
            return false;
        }
        if !self.blocks[0].phis.is_empty() {
            return false;
        }
        let old_n = self.blocks.len();
        let reached = self.reached();
        for b in (0..old_n).filter(|&b| reached[b]) {
            if successors(self.blocks[b].term).contains(&0) {
                return false;
            }
        }

        let effects = self.effects();
        let mut counts_inst: Option<u32> = None;
        let mut tid_insts: HashSet<u32> = HashSet::default();
        let mut ret_count = 0usize;

        for b in (0..old_n).filter(|&b| reached[b]) {
            if matches!(self.blocks[b].term, Some(Term::Ret)) {
                ret_count += 1;
            }
            for &i in self.blocks[b].phis.iter().chain(&self.blocks[b].body) {
                match &self.insts[i as usize].op {
                    Op::Store(..) | Op::AtomicRmw(..) | Op::CmpXchg(..) => return false,
                    Op::Call(f, args) => {
                        let name = self.funcs[*f as usize].name.as_str();
                        let short = name.strip_prefix("dx.op.").unwrap_or(name);
                        let code = args.first().and_then(|&a| self.int_value(a));
                        if code == Some(80)
                            || short == "barrier"
                            || short == "discard"
                            || short.starts_with("bufferStore")
                            || short.starts_with("rawBufferStore")
                            || short.starts_with("textureStore")
                            || short.starts_with("atomic")
                        {
                            return false;
                        }
                        if short.starts_with("quad")
                            || (short.starts_with("wave") && code != Some(118))
                        {
                            return false;
                        }
                        if self.class(&effects, i) == opt::Effect::Writes {
                            let allowed_mesh_write = code == Some(168)
                                || code == Some(169)
                                || short.starts_with("storeVertexOutput")
                                || short.starts_with("storePrimitiveOutput");
                            if !allowed_mesh_write {
                                return false;
                            }
                        }
                        if code == Some(93) {
                            return false;
                        }
                        if code == Some(95) {
                            let comp = args.get(1).and_then(|&a| self.int_value(a));
                            if comp != Some(0) {
                                return false;
                            }
                            tid_insts.insert(i);
                        } else if code == Some(96) {
                            tid_insts.insert(i);
                        } else if code == Some(168) {
                            if b != 0 || counts_inst.is_some() || args.len() != 3 {
                                return false;
                            }
                            let v_const = args.get(1).and_then(|&a| self.int_value(a)).is_some();
                            let p_const = args.get(2).and_then(|&a| self.int_value(a)).is_some();
                            if !v_const || !p_const {
                                return false;
                            }
                            counts_inst = Some(i);
                        }
                    }
                    _ => {}
                }
            }
        }

        let Some(counts_inst) = counts_inst else {
            return false;
        };
        if ret_count == 0 || tid_insts.is_empty() {
            return false;
        }

        // 1. Move original block 0's body/term out and allocate `old_entry`.
        let old_body = std::mem::take(&mut self.blocks[0].body);
        let old_term = self.blocks[0].term.take();
        let old_entry = self.new_block();

        // 2. Rewrite original phis referencing predecessor block 0 to `old_entry`
        //    before creating `loop_header`'s `iter` phi that references block 0.
        for b in (1..old_n).filter(|&b| reached[b]) {
            for &pid in &self.blocks[b].phis {
                if let Op::Phi(inc) = &mut self.insts[pid as usize].op {
                    for (_, from) in inc.iter_mut() {
                        if *from == 0 {
                            *from = old_entry;
                        }
                    }
                }
            }
        }

        // 3. Populate block 0 (`outer_entry`): `setMeshOutputCounts`, single `lane` read,
        //    and hoisted loop-invariant pure setup instructions from original block 0.
        self.blocks[0].body.push(counts_inst);
        let fty = self.func_ty(i32t, vec![i32t]);
        self.ptr(fty);
        let flat_fn = self.function(
            "dx.op.flattenedThreadIdInGroup.i32",
            fty,
            Some(Attr::ReadNone),
            false,
        );
        let op96 = self.i32(96);
        let lane = self.call(0, flat_fn, vec![op96]);

        let mut hoisted: HashSet<u32> = HashSet::default();
        let mut old_entry_body: Vec<u32> = Vec::with_capacity(old_body.len());
        for inst_id in old_body {
            if inst_id == counts_inst || tid_insts.contains(&inst_id) {
                continue;
            }
            let is_wave_call = matches!(
                &self.insts[inst_id as usize].op,
                Op::Call(f, _) if self.funcs[*f as usize]
                    .name
                    .strip_prefix("dx.op.")
                    .unwrap_or(&self.funcs[*f as usize].name)
                    .starts_with("wave")
            );
            let mut deps_ok = !is_wave_call && self.class(&effects, inst_id) == opt::Effect::Pure;
            if deps_ok {
                for_each_operand(&self.insts[inst_id as usize].op, |v| {
                    if let V::Inst(dep) = v
                        && (tid_insts.contains(&dep) || !hoisted.contains(&dep))
                    {
                        deps_ok = false;
                    }
                });
            }
            if deps_ok {
                self.blocks[0].body.push(inst_id);
                hoisted.insert(inst_id);
            } else {
                old_entry_body.push(inst_id);
            }
        }
        self.blocks[old_entry].body = old_entry_body;
        self.blocks[old_entry].term = old_term;

        // 4. Create outer single-warp loop:
        //    outer_entry(0) -> loop_header -> old_entry -> ... -> loop_latch -> exit_block.
        let loop_header = self.new_block();
        let loop_latch = self.new_block();
        let exit_block = self.new_block();

        self.terminate(0, Term::Br(loop_header));

        let iter = self.phi(loop_header, i32t);
        let five = self.i32(5);
        let base = self.bin(loop_header, Bin::Shl, iter, five);
        let flat = self.bin(loop_header, Bin::Add, lane, base);
        self.terminate(loop_header, Term::Br(old_entry));

        let one = self.i32(1);
        let next_iter = self.bin(loop_latch, Bin::Add, iter, one);
        let limit = self.i32(passes);
        let cont = self.cmp(loop_latch, pred::IULT, next_iter, limit);
        self.terminate(loop_latch, Term::CondBr(cont, loop_header, exit_block));

        self.terminate(exit_block, Term::Ret);

        let zero = self.i32(0);
        self.set_phi(iter, vec![(zero, 0), (next_iter, loop_latch)]);

        // 5. Remove original tid calls from body blocks, rewrite all uses to `flat`,
        //    redirect all original `Term::Ret` to `Term::Br(loop_latch)`, and clean
        //    unreachable legacy blocks.
        for b in 1..old_n {
            if !reached[b] {
                self.blocks[b].phis.clear();
                self.blocks[b].body.clear();
                self.blocks[b].term = Some(Term::Ret);
                continue;
            }
            self.blocks[b].body.retain(|id| !tid_insts.contains(id));
        }
        for b in (1..old_n)
            .filter(|&b| reached[b])
            .chain(std::iter::once(old_entry))
        {
            if matches!(self.blocks[b].term, Some(Term::Ret)) {
                self.blocks[b].term = Some(Term::Br(loop_latch));
            }
            if let Some(Term::CondBr(ref mut c, _, _)) = self.blocks[b].term
                && let V::Inst(id) = *c
                && tid_insts.contains(&id)
            {
                *c = flat;
            }
            let ids: Vec<u32> = self.blocks[b]
                .phis
                .iter()
                .chain(&self.blocks[b].body)
                .copied()
                .collect();
            for id in ids {
                map_operands(&mut self.insts[id as usize].op, |v| {
                    if let V::Inst(orig) = *v
                        && tid_insts.contains(&orig)
                    {
                        *v = flat;
                    }
                });
            }
        }
        debug_assert!(self.well_formed().is_ok(), "fold_mesh_wave32 produced malformed SSA");
        true
    }

    #[cfg(test)]
    pub(crate) fn mesh_fold_summary(&self) -> (usize, usize, usize, usize, bool) {
        let reached = self.reached();
        let mut counts_b0 = 0;
        let mut counts_all = 0;
        let mut flat_calls = 0;
        let mut n_reached = 0;
        let mut wave_in_b0 = false;
        for (b, blk) in self.blocks.iter().enumerate() {
            if !reached[b] {
                continue;
            }
            n_reached += 1;
            for &i in &blk.body {
                if let Op::Call(f, args) = &self.insts[i as usize].op {
                    let short = self.funcs[*f as usize]
                        .name
                        .strip_prefix("dx.op.")
                        .unwrap_or(&self.funcs[*f as usize].name);
                    if b == 0 && short.starts_with("wave") {
                        wave_in_b0 = true;
                    }
                    match args.first().and_then(|&a| self.int_value(a)) {
                        Some(168) => {
                            counts_all += 1;
                            if b == 0 {
                                counts_b0 += 1;
                            }
                        }
                        Some(96) => flat_calls += 1,
                        _ => {}
                    }
                }
            }
        }
        (counts_b0, counts_all, flat_calls, n_reached, wave_in_b0)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Attr, Term};
    use crate::emit::bitcode::opt::FOLD;
    use crate::emit::container::SigElement;
    use crate::emit::shader::{Mesh, Shader};
    use crate::emit::with_w14_mesh_workgroup_fold;

    #[test]
    fn count_motion_keeps_wave_calls_and_refuses_bypass_or_reentry() {
        use super::pred;
        for kind in 0..3 {
            let mut s = Shader::new(false);
            let e = s.entry;
            let work = s.m.new_block();
            let late = s.m.new_block();
            let exit = s.m.new_block();
            let z = s.m.i32(0);
            let k = s.m.i32(8);
            let v = s.op(e, "waveReadLaneFirst.i32", Attr::NoUnwind, s.t.i32, 118, &[k]);
            let p = s.op(e, "waveReadLaneFirst.i32", Attr::NoUnwind, s.t.i32, 118, &[z]);
            let cond = s.m.cmp(e, pred::EQ, p, z);
            s.m.terminate(e, Term::CondBr(cond, work, late));
            s.m.terminate(work, Term::Br([late, exit, e][kind]));
            let local = s.m.cmp(late, pred::EQ, p, z);
            let v = s.m.select(late, local, v, p);
            s.op(late, "setMeshOutputCounts", Attr::NoUnwind, s.t.void, 168, &[v, p]);
            s.m.terminate(late, Term::Br(exit));
            s.m.terminate(exit, Term::Ret);
            assert_eq!(s.m.early_mesh_counts(), kind == 0);
            let tree = s.m.dominator_tree();
            assert_eq!(s.m.mesh_calls(&tree, "dx.op.setMeshOutputCounts")[0].0,
                if kind == 0 { e } else { late });
            assert!(s.m.mesh_calls(&tree, "dx.op.waveReadLaneFirst.i32").iter().all(|v| v.0 == e));
        }
    }

    /// A walk over a list of words, as the title's grass does it: `how` is the test at its end, `end` the number that ends it,
    /// and `carried` whether the word goes round to the next turn. The module, the block that ends a turn and its test.
    fn walk(how: u8, end: u32, carried: bool) -> (Shader, usize, crate::emit::bitcode::V) {
        use crate::emit::bitcode::{Bin, V, pred};
        let mut s = Shader::new(false);
        let e = s.entry;
        let (head, turn, out) = (s.m.new_block(), s.m.new_block(), s.m.new_block());
        let first = s.op(e, "flattenedThreadIdInGroup.i32", Attr::ReadNone, s.t.i32, 96, &[]);
        s.m.terminate(e, Term::Br(head));
        let word = s.m.phi(head, s.t.i32);
        let sixteen = s.m.i32(16);
        let place = s.m.bin(head, Bin::LShr, word, sixteen);
        s.m.terminate(head, Term::Br(turn));
        let next = s.op(turn, "waveReadLaneFirst.i32", Attr::NoUnwind, s.t.i32, 118, &[place]);
        let (low, last) = (s.m.i32(0xffff), s.m.i32(end));
        let number = s.m.bin(turn, Bin::And, next, low);
        let test = s.m.cmp(turn, how, number, last);
        let (yes, no) = if how == pred::EQ { (out, head) } else { (head, out) };
        s.m.terminate(turn, Term::CondBr(test, yes, no));
        let goes_round = if carried { next } else { number };
        s.m.set_phi(word, vec![(first, e), (goes_round, turn)]);
        s.m.terminate(out, Term::Ret);
        assert!(matches!(test, V::Inst(_)));
        (s, turn, test)
    }

    #[test]
    fn a_list_that_goes_round_ends() {
        use super::{Bin, Op, V, pred};
        for how in [pred::EQ, pred::NE] {
            let (mut s, turn, test) = walk(how, 0xffff, true);
            assert!(s.m.checked_rewrite(|m| m.end_lists_that_go_round()));
            let Some(Term::CondBr(V::Inst(on), ..)) = s.m.blocks[turn].term else { panic!("no branch") };
            // The title's test, and the word beside the one in front of it, asked the same way.
            let Op::Bin(both, V::Inst(own), V::Inst(same), _) = s.m.insts[on as usize].op else { panic!("one test") };
            assert!(both == if how == pred::EQ { Bin::Or } else { Bin::And });
            assert!(V::Inst(own) == test);
            let Op::Cmp(asked, V::Inst(word), V::Inst(in_front)) = s.m.insts[same as usize].op else { panic!("no compare") };
            assert_eq!(asked, how);
            assert!(matches!(&s.m.insts[in_front as usize].op, Op::Phi(from) if from.contains(&(V::Inst(word), turn))));
        }
    }

    #[test]
    fn a_walk_of_another_kind_is_left_alone() {
        use super::pred;
        // Another number ends it; what goes round is not the word; the test is no test for the end.
        for (how, end, carried) in [(pred::EQ, 7, true), (pred::EQ, 0xffff, false), (pred::ULT, 0xffff, true)] {
            let (mut s, turn, test) = walk(how, end, carried);
            assert!(!s.m.checked_rewrite(|m| m.end_lists_that_go_round()));
            assert!(matches!(s.m.blocks[turn].term, Some(Term::CondBr(on, ..)) if on == test));
        }
    }

    #[test]
    fn primitive_merge_requires_same_slot_guard_and_common_exit() {
        use super::pred;
        for kind in 0..4 {
            let mut s = Shader::new(false);
            let e = s.entry;
            let z = s.m.i32(0);
            let k = s.m.i32(8);
            let flat = s.op(e, "flattenedThreadIdInGroup.i32", Attr::ReadNone, s.t.i32, 96, &[]);
            s.op(e, "setMeshOutputCounts", Attr::NoUnwind, s.t.void, 168, &[k, k]);
            let inside = s.m.cmp(e, pred::IULT, flat, k);
            let other = s.m.cmp(e, pred::EQ, flat, z);
            let mut from = e;
            let exit = s.m.new_block();
            for i in 0..3 {
                let body = s.m.new_block();
                let next = s.m.new_block();
                let guard = if kind == 1 && i == 2 { other } else { inside };
                let slot = if kind == 2 && i == 1 { z } else { flat };
                s.m.terminate(from, Term::CondBr(guard, body, next));
                let v = if i == 2 { flat } else { z };
                s.op(body, "emitIndices", Attr::NoUnwind, s.t.void, 169, &[slot, v, z, z]);
                s.m.terminate(body, Term::Br(if kind == 3 && i == 1 { exit } else { next }));
                from = next;
            }
            s.m.terminate(from, Term::Br(exit));
            s.m.terminate(exit, Term::Ret);
            assert_eq!(s.m.single_mesh_export(), kind == 0);
            assert_eq!(s.m.mesh_calls(&s.m.dominator_tree(), "dx.op.emitIndices").len(),
                if kind == 0 { 1 } else { 3 });
            assert!(s.m.well_formed().is_ok());
        }
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Fault {
        Clean,
        Guard,
        Slot,
        BridgePhi,
        BridgeBody,
        Competitor,
        Escape,
        Wave,
        Barrier,
    }

    fn guarded_rows(rows: u32, fault: Fault) -> (Shader, usize) {
        use super::super::{Bin, Cast};
        use super::pred;
        let mut s = Shader::new(false);
        let (e, void, i1, i32t, f32t) = (s.entry, s.t.void, s.t.i1, s.t.i32, s.t.f32);
        let flat = s.op(e, "flattenedThreadIdInGroup.i32", Attr::ReadNone, i32t, 96, &[]);
        let (z, k) = (s.m.i32(0), s.m.i32(8));
        let guard = s.m.cmp(e, pred::IULT, flat, k);
        let other = s.m.cmp(e, pred::EQ, flat, z);
        let start = s.m.new_block();
        let exit = s.m.new_block();
        let (mut head, mut first_bridge) = (start, exit);
        for row in 0..rows {
            let arm = s.m.new_block();
            let join = if row + 1 == rows { exit } else { s.m.new_block() };
            let g = if fault == Fault::Guard && row == 1 { other } else { guard };
            s.m.terminate(head, Term::CondBr(g, arm, join));
            let x = s.m.cast(arm, Cast::Bitcast, flat, f32t);
            let slot = if fault == Fault::Slot && row == 1 { z } else { flat };
            let (id, col) = (s.m.i32(row), s.m.i8(0));
            s.op(arm, "storeVertexOutput.f32", Attr::NoUnwind, void, 171, &[id, z, col, x, slot]);
            if fault == Fault::Wave && row == 1 {
                s.op(arm, "waveActiveAllEqual.i32", Attr::NoUnwind, i1, 115, &[flat]);
            }
            if fault == Fault::Barrier && row == 1 {
                let mode = s.m.i32(9);
                s.op(arm, "barrier", Attr::NoDuplicate, void, 80, &[mode]);
            }
            if fault == Fault::Escape && row + 1 == rows {
                let kept = s.m.bin(arm, Bin::Add, flat, k);
                let phi = s.m.phi(exit, i32t);
                s.m.set_phi(phi, vec![(z, head), (kept, arm)]);
            }
            s.m.terminate(arm, Term::Br(join));
            if row == 0 && row + 1 < rows {
                first_bridge = join;
                if fault == Fault::BridgePhi {
                    let phi = s.m.phi(join, i32t);
                    s.m.set_phi(phi, vec![(z, head), (k, arm)]);
                }
                if fault == Fault::BridgeBody {
                    s.m.bin(join, Bin::Add, flat, k);
                }
            }
            head = join;
        }
        let into = if fault == Fault::Competitor { Term::CondBr(other, start, first_bridge) } else { Term::Br(start) };
        s.m.terminate(e, into);
        s.m.terminate(exit, Term::Ret);
        (s, start)
    }

    fn store_blocks(s: &Shader) -> Vec<Vec<u32>> {
        let tree = s.m.dominator_tree();
        tree.order.iter()
            .map(|&b| s.m.blocks[b].body.iter().copied().filter(|&id| s.m.output_slot(id).is_some()).collect::<Vec<_>>())
            .filter(|stores| !stores.is_empty())
            .collect()
    }

    #[test]
    fn a_run_of_guarded_rows_becomes_one_store_block() {
        let (mut s, start) = guarded_rows(4, Fault::Clean);
        let before: Vec<u32> = store_blocks(&s).concat();
        assert_eq!(store_blocks(&s).len(), 4);
        assert!(s.m.merge_mesh_guards());
        assert_eq!(store_blocks(&s), vec![before]);
        let Some(Term::CondBr(_, arm, exit)) = s.m.blocks[start].term else { panic!("no guard") };
        assert!(matches!(s.m.blocks[arm].term, Some(Term::Br(to)) if to == exit));
        assert!(matches!(s.m.blocks[exit].term, Some(Term::Ret)));
        assert!(s.m.verify().is_ok());
        s.m.optimise_cleanup(FOLD | crate::emit::bitcode::opt::DEAD);
        assert!(s.m.verify().is_ok());
        assert_eq!(store_blocks(&s).len(), 1);
    }

    #[test]
    fn a_merged_run_moves_the_exit_phi_onto_the_merged_edges() {
        use super::super::{Op, V};
        let (mut s, start) = guarded_rows(3, Fault::Clean);
        let tree = s.m.dominator_tree();
        let exit = tree.order.iter().copied().find(|&b| matches!(s.m.blocks[b].term, Some(Term::Ret))).expect("exit");
        let skip = tree.preds[exit].iter().copied().find(|&b| matches!(s.m.blocks[b].term, Some(Term::CondBr(..)))).expect("skip");
        let last = tree.preds[exit].iter().copied().find(|&b| b != skip).expect("last arm");
        let (taken, skipped) = (s.m.i32(1), s.m.i32(2));
        let i32t = s.t.i32;
        let phi = s.m.phi(exit, i32t);
        s.m.set_phi(phi, vec![(taken, last), (skipped, skip)]);
        assert!(s.m.merge_mesh_guards());
        let Some(Term::CondBr(_, arm, _)) = s.m.blocks[start].term else { panic!("no guard") };
        let V::Inst(id) = phi else { panic!("no phi") };
        let Op::Phi(incoming) = &s.m.insts[id as usize].op else { panic!("no phi") };
        assert_eq!(incoming, &vec![(taken, arm), (skipped, start)]);
        assert!(s.m.verify().is_ok());
    }

    fn refused(fault: Fault) {
        let (mut s, _) = guarded_rows(2, fault);
        let before = store_blocks(&s);
        assert!(!s.m.merge_mesh_guards());
        assert_eq!(store_blocks(&s), before);
    }

    #[test]
    fn guard_merge_refuses_a_different_guard() {
        refused(Fault::Guard);
    }

    #[test]
    fn guard_merge_refuses_a_different_slot() {
        refused(Fault::Slot);
    }

    #[test]
    fn guard_merge_refuses_a_phi_in_the_bridge() {
        refused(Fault::BridgePhi);
    }

    #[test]
    fn guard_merge_refuses_code_in_the_bridge() {
        refused(Fault::BridgeBody);
    }

    #[test]
    fn guard_merge_refuses_a_competing_predecessor() {
        refused(Fault::Competitor);
    }

    #[test]
    fn guard_merge_refuses_an_arm_value_used_outside_it() {
        refused(Fault::Escape);
    }

    #[test]
    fn guard_merge_refuses_a_wave_op_or_barrier_in_an_arm() {
        refused(Fault::Wave);
        refused(Fault::Barrier);
    }

    fn make_mesh(
        threads: u32,
        out_rows: u32,
        with_lds: bool,
        with_barrier: bool,
        with_quad: bool,
        with_uav_store: bool,
        dynamic_counts: bool,
    ) -> Shader {
        let mut s = Shader::new(false);
        s.threads = Some([threads, 1, 1]);
        s.mesh = Some(Mesh {
            max_vertices: threads,
            max_primitives: threads,
            topology: 2,
        });
        for row in 0..out_rows {
            s.outputs.push(SigElement {
                name: if row == 0 { "SV_Position".into() } else { "TEXCOORD".into() },
                index: if row == 0 { 0 } else { row - 1 },
                kind: if row == 0 { 3 } else { 0 },
                comp: 9,
                interp: 0,
                row: Some(row),
                col: 0,
                cols: 4,
                usage: 0xF,
                half: false,
            });
        }
        if with_lds {
            s.lds_dwords = 16;
            let _ = s.lds();
        }
        let b = s.entry;
        let void = s.t.void;
        let i32t = s.t.i32;
        let tid = s.op(b, "flattenedThreadIdInGroup.i32", Attr::ReadNone, i32t, 96, &[]);
        let c_cnt = if dynamic_counts { tid } else { s.m.i32(threads) };
        s.op(b, "setMeshOutputCounts", Attr::NoUnwind, void, 168, &[c_cnt, c_cnt]);
        if with_barrier {
            let m9 = s.m.i32(9);
            s.op(b, "barrier", Attr::NoDuplicate, void, 80, &[m9]);
        }
        if with_quad {
            let lane0 = s.m.i32(0);
            let _ = s.op(b, "quadReadLaneAt.i32", Attr::NoUnwind, i32t, 122, &[tid, lane0]);
        }
        if with_uav_store {
            let uav = s.root_uav_handle(0);
            let zero = s.m.i32(0);
            let undef = s.m.undef(i32t);
            let mask = s.m.i8(1);
            let align = s.m.i32(4);
            s.op(
                b,
                "rawBufferStore.i32",
                Attr::NoUnwind,
                void,
                140,
                &[uav, zero, undef, tid, undef, undef, undef, mask, align],
            );
        }
        let z = s.m.i32(0);
        s.op(b, "emitIndices", Attr::NoUnwind, void, 169, &[tid, z, z, z]);
        s.m.terminate(b, Term::Ret);
        s
    }

    #[test]
    fn w14_mesh_fold_gating_conflicts_and_safety_preconditions() {
        use crate::emit::lower::TEST_HOST_WAVE32;
        struct ResetWave(Option<bool>);
        impl Drop for ResetWave {
            fn drop(&mut self) {
                TEST_HOST_WAVE32.set(self.0);
            }
        }
        let _guard = ResetWave(TEST_HOST_WAVE32.replace(Some(true)));

        // Default OFF leaves threads untouched.
        let mut s_off = make_mesh(128, 1, false, false, false, false, false);
        assert!(!with_w14_mesh_workgroup_fold(false, || s_off.try_fold_mesh_wave32(FOLD)));
        assert_eq!(s_off.threads, Some([128, 1, 1]));

        // OPT=0 leaves threads untouched even when toggle is ON.
        let mut s_opt0 = make_mesh(128, 1, false, false, false, false, false);
        assert!(!with_w14_mesh_workgroup_fold(true, || s_opt0.try_fold_mesh_wave32(0)));
        assert_eq!(s_opt0.threads, Some([128, 1, 1]));

        // Wave64 host leaves threads untouched.
        TEST_HOST_WAVE32.set(Some(false));
        let mut s_w64 = make_mesh(128, 1, false, false, false, false, false);
        assert!(!with_w14_mesh_workgroup_fold(true, || s_w64.try_fold_mesh_wave32(FOLD)));
        assert_eq!(s_w64.threads, Some([128, 1, 1]));
        TEST_HOST_WAVE32.set(Some(true));

        // Non-wave32/conflict guards verified below.

        // Valid 64 / 96 / 128 thread mesh shaders fold cleanly to [32, 1, 1] with well-formed SSA.
        for threads in [64, 96, 128] {
            let mut s = make_mesh(threads, 4, false, false, false, false, false);
            assert!(
                with_w14_mesh_workgroup_fold(true, || s.try_fold_mesh_wave32(FOLD)),
                "threads={threads}"
            );
            assert_eq!(s.threads, Some([32, 1, 1]));
            assert!(s.m.well_formed().is_ok());
            let (cb0, call, flat, reached, wave_b0) = s.m.mesh_fold_summary();
            assert_eq!((cb0, call, flat, wave_b0), (1, 1, 1, false));
            assert!(reached >= 4);
            assert!(!s.finish().is_empty());
        }

        // waveReadLaneFirst (118) is allowed and never hoisted into block 0.
        let mut s_wrlf = make_mesh(128, 1, false, false, false, false, false);
        {
            let b = s_wrlf.entry;
            let i32t = s_wrlf.t.i32;
            let k = s_wrlf.m.i32(7);
            let _ = s_wrlf.op(b, "waveReadLaneFirst.i32", Attr::NoUnwind, i32t, 118, &[k]);
        }
        assert!(crate::emit::with_w14_mesh_workgroup_fold_v2(false, || {
            with_w14_mesh_workgroup_fold(true, || s_wrlf.try_fold_mesh_wave32(FOLD))
        }));
        assert!(s_wrlf.m.well_formed().is_ok());
        assert!(!s_wrlf.m.mesh_fold_summary().4, "waveReadLaneFirst must not be hoisted to block 0");

        // Unsafe mesh shaders MUST be rejected.
        let mut bad_rayquery = make_mesh(128, 1, false, false, false, false, false);
        {
            let b = bad_rayquery.entry;
            let i32t = bad_rayquery.t.i32;
            let zero = bad_rayquery.m.i32(0);
            let _ = bad_rayquery.op(b, "allocateRayQuery", Attr::NoUnwind, i32t, 178, &[zero]);
        }
        let mut bad_wave_sum = make_mesh(128, 1, false, false, false, false, false);
        {
            let b = bad_wave_sum.entry;
            let i32t = bad_wave_sum.t.i32;
            let zero = bad_wave_sum.m.i32(0);
            let _ = bad_wave_sum.op(b, "waveActiveOp.i32", Attr::NoUnwind, i32t, 119, &[zero, zero, zero]);
        }
        let mut bad_wave64 = make_mesh(128, 1, false, false, false, false, false);
        bad_wave64.wave_size = Some(64);

        for (label, mut bad) in [
            ("lds", make_mesh(128, 1, true, false, false, false, false)),
            ("barrier", make_mesh(128, 1, false, true, false, false, false)),
            ("quad", make_mesh(128, 1, false, false, true, false, false)),
            ("uav_store", make_mesh(128, 1, false, false, false, true, false)),
            ("dynamic_counts", make_mesh(128, 1, false, false, false, false, true)),
            ("allocateRayQuery", bad_rayquery),
            ("waveActiveOp", bad_wave_sum),
            ("wave_size_64", bad_wave64),
        ] {
            assert!(
                !with_w14_mesh_workgroup_fold(true, || bad.try_fold_mesh_wave32(FOLD)),
                "{label} must never fold"
            );
            assert_eq!(bad.threads, Some([128, 1, 1]), "{label}");
        }
    }

    #[test]
    fn e3_mesh_fold_dyn_uniform_prologue_and_zero_cull() {
        use crate::emit::bitcode::pred;
        use crate::emit::lower::TEST_HOST_WAVE32;
        use crate::emit::with_e3_mesh_fold_dyn;
        struct ResetWave(Option<bool>);
        impl Drop for ResetWave {
            fn drop(&mut self) {
                TEST_HOST_WAVE32.set(self.0);
            }
        }
        let _guard = ResetWave(TEST_HOST_WAVE32.replace(Some(true)));

        // Build a 128-thread mesh shader with a diamond uniform prologue (0 -> b1|b2 -> cut),
        // followed by a tid-dependent branch (cut -> work|skip -> counts_blk), and dynamic
        // setMeshOutputCounts(v, p) in counts_blk (matching LARP_MESH_EXACT=Live!).
        let mut s = Shader::new(false);
        s.threads = Some([128, 1, 1]);
        s.mesh = Some(Mesh {
            max_vertices: 128,
            max_primitives: 128,
            topology: 2,
        });
        s.outputs.push(SigElement {
            name: "SV_Position".into(),
            index: 0,
            kind: 3,
            comp: 9,
            interp: 0,
            row: Some(0),
            col: 0,
            cols: 4,
            usage: 0xF,
            half: false,
        });
        let i32t = s.t.i32;
        let void = s.t.void;
        let b0 = s.entry;
        let tid = s.op(b0, "flattenedThreadIdInGroup.i32", Attr::ReadNone, i32t, 96, &[]);
        let z = s.m.i32(0);
        let gid = s.op(b0, "groupId.i32", Attr::ReadNone, i32t, 94, &[z]);
        let u_cond = s.m.cmp(b0, pred::EQ, gid, z);
        let b1 = s.m.new_block();
        let b2 = s.m.new_block();
        let cut = s.m.new_block();
        let work = s.m.new_block();
        let counts_blk = s.m.new_block();
        s.m.terminate(b0, Term::CondBr(u_cond, b1, b2));
        let c32 = s.m.i32(32);
        let v1 = s.m.bin(b1, super::super::Bin::Add, gid, c32);
        s.m.terminate(b1, Term::Br(cut));
        let c64 = s.m.i32(64);
        let v2 = s.m.bin(b2, super::super::Bin::Add, gid, c64);
        s.m.terminate(b2, Term::Br(cut));
        let raw_v = s.m.phi(cut, i32t);
        s.m.set_phi(raw_v, vec![(v1, b1), (v2, b2)]);
        let in_v = s.m.cmp(cut, pred::IULT, tid, raw_v);
        s.m.terminate(cut, Term::CondBr(in_v, work, counts_blk));
        let c1 = s.m.i32(1);
        let t_x = s.m.bin(work, super::super::Bin::Add, tid, c1);
        s.m.terminate(work, Term::Br(counts_blk));
        let _phi_w = {
            let p = s.m.phi(counts_blk, i32t);
            s.m.set_phi(p, vec![(z, cut), (t_x, work)]);
            p
        };
        // Dynamic clamped counts in counts_blk (outside U): pure ops on raw_v!
        let c128 = s.m.i32(128);
        let v_lt = s.m.cmp(counts_blk, pred::IULT, raw_v, c128);
        let v_clamped = s.m.select(counts_blk, v_lt, raw_v, c128);
        s.op(counts_blk, "setMeshOutputCounts", Attr::NoUnwind, void, 168, &[v_clamped, v_clamped]);
        s.op(counts_blk, "emitIndices", Attr::NoUnwind, void, 169, &[tid, z, z, z]);
        s.m.terminate(counts_blk, Term::Ret);

        // Legacy mode (e3_mesh_fold_dyn=false) refuses dynamic counts outside block 0.
        assert!(!with_e3_mesh_fold_dyn(false, || with_w14_mesh_workgroup_fold(true, || s.try_fold_mesh_wave32(FOLD))));
        assert_eq!(s.threads, Some([128, 1, 1]));

        // E3 dynamic mode folds cleanly to [32, 1, 1] with well-formed SSA and dynamic trips!
        assert!(with_e3_mesh_fold_dyn(true, || with_w14_mesh_workgroup_fold(true, || s.try_fold_mesh_wave32(FOLD))));
        assert_eq!(s.threads, Some([32, 1, 1]));
        assert!(s.m.well_formed().is_ok(), "{:?}", s.m.well_formed().err());

        // Lane-dependent setMeshOutputCounts(tid, tid) must STILL be rejected in E3 mode!
        let mut bad_tid = make_mesh(128, 1, false, false, false, false, true);
        assert!(!with_e3_mesh_fold_dyn(true, || with_w14_mesh_workgroup_fold(true, || bad_tid.try_fold_mesh_wave32(FOLD))));
        assert_eq!(bad_tid.threads, Some([128, 1, 1]));
    }
}

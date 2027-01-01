use crate::det::{HashMap, HashSet};

use super::pressure::{HALF_REG, post_dominators};
use super::trial::Fit;
use super::*;

const REG_STEP: usize = 8;
const FREE_REGS: usize = 64;
const SPILL_REGS: usize = 168;
/// How many registers a folded mesh program may need at its worst place once what is common to its
/// passes stands in front of them.
const LIFTED_REGS: usize = 192;

const STEADY_READS: [&str; 7] = [
    "rawBufferLoad",
    "bufferLoad",
    "cbufferLoadLegacy",
    "createHandleFromHeap",
    "createHandleFromBinding",
    "annotateHandle",
    "waveReadLaneFirst",
];

type Hoist = Vec<(usize, u32)>;

fn keeps_occupancy(before: usize, after: usize) -> bool {
    let (before, after) = (before.div_ceil(HALF_REG), after.div_ceil(HALF_REG));
    if before >= SPILL_REGS {
        return after <= before;
    }
    after <= FREE_REGS || after.div_ceil(REG_STEP) <= before.div_ceil(REG_STEP)
}

impl Module {
    pub(super) fn hoist_fitting(&mut self, hoists: &[Hoist]) -> usize {
        if hoists.is_empty() {
            return 0;
        }
        let before = self.register_peak();
        let (taken, _) = self.apply_fitting(
            hoists.len(),
            Fit::Prefix,
            |after| keeps_occupancy(before, after),
            |m, take| take.iter().for_each(|&n| m.hoist_to_entry(&hoists[n])),
        );
        taken.len()
    }

    fn hoist_to_entry(&mut self, hoist: &Hoist) {
        for &(b, i) in hoist {
            self.blocks[b].body.retain(|&x| x != i);
            self.blocks[0].body.push(i);
        }
    }

    pub(super) fn always_run_blocks(
        &self,
        from: usize,
        until: Option<usize>,
    ) -> Option<Vec<usize>> {
        let tree = self.dominator_tree();
        let pd = post_dominators(self, &tree);
        let mut blocks = Vec::new();
        let mut b = from;
        loop {
            b = *pd.get(b)?;
            if Some(b) == until || b == self.blocks.len() {
                return Some(blocks);
            }
            if b > self.blocks.len() || blocks.len() >= self.blocks.len() {
                return None;
            }
            if !self.cycles_back(b, until) {
                blocks.push(b);
            }
        }
    }

    fn cycles_back(&self, from: usize, avoid: Option<usize>) -> bool {
        let mut seen = vec![false; self.blocks.len()];
        let mut work: Vec<usize> = successors(self.blocks[from].term).to_vec();
        while let Some(b) = work.pop() {
            if b == from {
                return true;
            }
            if Some(b) == avoid || std::mem::replace(&mut seen[b], true) {
                continue;
            }
            work.extend(successors(self.blocks[b].term).iter().copied());
        }
        false
    }

    pub(super) fn steady_read_hoists(&self, chain: &[usize]) -> Vec<Hoist> {
        let effects = self.effects();
        let mut steady = HashSet::default();
        for &i in &self.blocks[0].body {
            if !self.lane_dependent_call(i) && self.operands_within(i, &steady) {
                steady.insert(i);
            }
        }
        let mut arithmetic: HashMap<u32, (usize, usize)> = HashMap::default();
        let mut hoists = Vec::new();
        let mut rank = 0;
        for &b in chain {
            for &i in &self.blocks[b].body {
                rank += 1;
                let mut invariant = true;
                for_each_operand(&self.insts[i as usize].op, |v| {
                    if let V::Inst(d) = v
                        && !steady.contains(&d)
                        && !arithmetic.contains_key(&d)
                    {
                        invariant = false;
                    }
                });
                if !invariant {
                    continue;
                }
                if self.call_named(i, &STEADY_READS) {
                    let mut needed = Vec::new();
                    self.gather_arithmetic(i, &arithmetic, &mut needed);
                    needed.sort_unstable();
                    let mut hoist: Hoist = needed.into_iter().map(|(_, b, d)| (b, d)).collect();
                    hoist.push((b, i));
                    for &(_, d) in &hoist {
                        arithmetic.remove(&d);
                        steady.insert(d);
                    }
                    hoists.push(hoist);
                } else if self.class(&effects, i) == Effect::Pure && !self.lane_dependent_call(i) {
                    arithmetic.insert(i, (rank, b));
                }
            }
        }
        hoists
    }

    fn gather_arithmetic(
        &self,
        i: u32,
        arithmetic: &HashMap<u32, (usize, usize)>,
        into: &mut Vec<(usize, usize, u32)>,
    ) {
        let mut needed = Vec::new();
        for_each_operand(&self.insts[i as usize].op, |v| {
            if let V::Inst(d) = v
                && let Some(&(rank, b)) = arithmetic.get(&d)
            {
                needed.push((rank, b, d));
            }
        });
        for (rank, b, d) in needed {
            if into.iter().any(|&(_, _, x)| x == d) {
                continue;
            }
            into.push((rank, b, d));
            self.gather_arithmetic(d, arithmetic, into);
        }
    }

    fn operands_within(&self, i: u32, defined: &HashSet<u32>) -> bool {
        let mut within = true;
        for_each_operand(&self.insts[i as usize].op, |v| {
            if let V::Inst(d) = v
                && !defined.contains(&d)
            {
                within = false;
            }
        });
        within
    }

    fn call_short_name(&self, i: u32) -> Option<&str> {
        let Op::Call(f, _) = &self.insts[i as usize].op else {
            return None;
        };
        let name = self.funcs[*f as usize].name.as_str();
        Some(name.strip_prefix("dx.op.").unwrap_or(name))
    }

    fn call_named(&self, i: u32, prefixes: &[&str]) -> bool {
        self.call_short_name(i)
            .is_some_and(|short| prefixes.iter().any(|p| short.starts_with(p)))
    }

    fn lane_dependent_call(&self, i: u32) -> bool {
        matches!(self.insts[i as usize].op, Op::Phi(_))
            || self.call_named(i, &["wave", "quad", "threadId", "flattenedThreadId"])
                && !self.call_named(i, &["waveReadLaneFirst"])
    }
}


impl Module {
    /// Moves into block `0` each read that every iteration of the folded mesh loop runs at an
    /// address defined before the loop and independent of the lane, while the register peak keeps
    /// the warp's occupancy. Returns how many reads moved.
    /// Epoch-3 Lever #1 uniform-budgeted hoisting: hoists strictly wave-uniform
    /// (`UR*`-eligible) reads into `preheader` capped at `MAX_UNIFORM_SCALARS` (`24`)
    /// scalars with `0` varying loads — replacing the forbidden IR `register_peak()` check.
    pub(crate) fn hoist_folded_mesh_reads_at(
        &mut self,
        preheader: usize,
        header: usize,
        latch: usize,
    ) -> usize {
        if !crate::emit::mesh_fold_dyn() {
            return if preheader == 0 {
                self.hoist_folded_mesh_reads()
            } else {
                0
            };
        }
        const MAX_UNIFORM_SCALARS: usize = 24;
        if latch >= self.blocks.len() || latch == preheader {
            return 0;
        }
        let Some(chain) = self.always_run_blocks(header, Some(latch)) else {
            return 0;
        };
        let scalar_width = |m: &Self, id: u32| -> usize {
            match m.types.get(m.insts[id as usize].ty.0 as usize) {
                Some(TypeDef::Struct(_, fields)) => fields.len().clamp(1, 4),
                Some(TypeDef::Int(64)) | Some(TypeDef::Double) => 2,
                _ => 1,
            }
        };
        // Precompute total uses per instruction inside blocks outside the prologue (loop body).
        let tree_all = self.dominator_tree();
        let mut loop_uses = vec![0u32; self.insts.len()];
        for (bb, blk) in self.blocks.iter().enumerate() {
            if tree_all.dominates(bb, preheader) {
                continue;
            }
            for &id in blk.phis.iter().chain(&blk.body) {
                for_each_operand(&self.insts[id as usize].op, |v| {
                    if let V::Inst(u) = v {
                        loop_uses[u as usize] = loop_uses[u as usize].saturating_add(1);
                    }
                });
            }
            if let Some(Term::CondBr(V::Inst(u), _, _)) = blk.term {
                loop_uses[u as usize] = loop_uses[u as usize].saturating_add(1);
            }
        }
        let tree = self.dominator_tree();
        // Seed `steady` with all non-lane-dependent values defined in blocks dominating `preheader`.
        let mut steady = HashSet::default();
        for &b in &tree.order {
            if !tree.dominates(b, preheader) {
                continue;
            }
            for &p in &self.blocks[b].phis {
                // Prologue PHIs in blocks strictly dominating or equal to preheader are uniform
                // (verified by fold_mesh_wave32_dyn).
                steady.insert(p);
            }
            for &i in &self.blocks[b].body {
                if !self.lane_dependent_call(i) && self.operands_within(i, &steady) {
                    steady.insert(i);
                }
            }
        }
        if super::super::mesh_fold::lifts_all_that_is_common() {
            return self.lift_all_that_is_common(preheader, header, latch, steady);
        }
        let effects = self.effects();
        let mut arithmetic: HashMap<u32, (usize, usize)> = HashMap::default();
        let mut hoists: Vec<(Hoist, usize)> = Vec::new();
        let mut rank = 0usize;
        for &b in &chain {
            for &i in &self.blocks[b].body {
                rank += 1;
                let mut invariant = true;
                for_each_operand(&self.insts[i as usize].op, |v| {
                    if let V::Inst(d) = v
                        && !steady.contains(&d)
                        && !arithmetic.contains_key(&d)
                    {
                        invariant = false;
                    }
                });
                if !invariant {
                    continue;
                }
                if self.call_named(i, &STEADY_READS) {
                    // Never hoist varying loads: all operands are already proven in steady/arithmetic.
                    let mut needed = Vec::new();
                    self.gather_arithmetic(i, &arithmetic, &mut needed);
                    needed.sort_unstable();
                    let mut hoist: Hoist = needed.into_iter().map(|(_, bb, d)| (bb, d)).collect();
                    hoist.push((b, i));
                    // P2 fix: charge scalar width for BOTH the hoisted load and any hoisted
                    // dependencies that remain live in the loop outside this hoist group.
                    let mut internal_uses: HashMap<u32, u32> = HashMap::default();
                    for &(_, d) in &hoist {
                        for_each_operand(&self.insts[d as usize].op, |v| {
                            if let V::Inst(u) = v {
                                *internal_uses.entry(u).or_insert(0) += 1;
                            }
                        });
                    }
                    let mut scalar_cost = 0usize;
                    for &(_, d) in &hoist {
                        let iu = internal_uses.get(&d).copied().unwrap_or(0);
                        if d == i || loop_uses[d as usize] > iu {
                            scalar_cost += scalar_width(self, d);
                        }
                        arithmetic.remove(&d);
                        steady.insert(d);
                    }
                    hoists.push((hoist, scalar_cost));
                } else if self.class(&effects, i) == Effect::Pure && !self.lane_dependent_call(i) {
                    arithmetic.insert(i, (rank, b));
                }
            }
        }
        let mut budget_used = 0usize;
        let mut moved = 0usize;
        for (hoist, cost) in hoists {
            if budget_used + cost > MAX_UNIFORM_SCALARS {
                break;
            }
            for (b, i) in hoist {
                self.blocks[b].body.retain(|&x| x != i);
                self.blocks[preheader].body.push(i);
            }
            budget_used += cost;
            moved += 1;
        }
        moved
    }

    /// Moves into `preheader` all that gives every lane of every pass the same and that a group with
    /// something to give out works out anyway: reads (a folded program writes nothing that one could
    /// see), and what is made of them. `steady`: what is known there already. Returns how many moved.
    ///
    /// Not more than [`LIFTED_REGS`] leaves room for, unless the program needs more as it is. On an
    /// RTX 2060 the fold's own 24 reads left most of them in the loop; without any limit programs of
    /// several hundred registers took up to 17 % longer.
    fn lift_all_that_is_common(
        &mut self,
        preheader: usize,
        header: usize,
        latch: usize,
        mut steady: HashSet<u32>,
    ) -> usize {
        let effects = self.effects();
        let mut common: Vec<(usize, u32)> = Vec::new();
        for b in self.blocks_of_every_group(header, latch) {
            for &i in &self.blocks[b].body {
                let may = self.call_named(i, &STEADY_READS)
                    || self.class(&effects, i) == Effect::Pure && !self.lane_dependent_call(i);
                if may && self.operands_within(i, &steady) {
                    steady.insert(i);
                    common.push((b, i));
                }
            }
        }
        if common.is_empty() {
            return 0;
        }
        let most = self.register_peak().max(LIFTED_REGS * HALF_REG);
        let (taken, _) = self.apply_fitting(
            common.len(),
            Fit::Prefix,
            |after| after <= most,
            |m, take| {
                let from: HashSet<usize> = take.iter().map(|&n| common[n].0).collect();
                let gone: HashSet<u32> = take.iter().map(|&n| common[n].1).collect();
                for b in from {
                    m.blocks[b].body.retain(|i| !gone.contains(i));
                }
                m.blocks[preheader].body.extend(take.iter().map(|&n| common[n].1));
            },
        );
        taken.len()
    }

    pub(crate) fn hoist_folded_mesh_reads(&mut self) -> usize {
        let Some(Term::Br(header)) = self.blocks.first().and_then(|b| b.term) else {
            return 0;
        };
        let Some(latch) = (1..self.blocks.len()).find(
            |&b| matches!(self.blocks[b].term, Some(Term::CondBr(_, back, _)) if back == header),
        ) else {
            return 0;
        };
        let Some(chain) = self.always_run_blocks(header, Some(latch)) else {
            return 0;
        };
        let hoists = self.steady_read_hoists(&chain);
        self.hoist_fitting(&hoists)
    }
}

#[cfg(test)]
mod tests {
    use crate::emit::bitcode::opt::FOLD;
    use crate::det::HashSet;
    use crate::emit::bitcode::{Attr, Bin, Cast, Term, V, for_each_operand, pred};
    use crate::emit::container::SigElement;
    use crate::emit::shader::{Mesh, SLOT_SHIFTS, Shader};
    use crate::emit::{with_w14_mesh_workgroup_fold, with_w14_mesh_workgroup_fold_v2};

    struct Folded {
        s: Shader,
        shared: u32,
        guarded: u32,
        per_lane: u32,
        lane_read: u32,
    }

    fn row_read(s: &mut Shader, b: usize, at: V) -> V {
        let handle = s.root_srv_handle(SLOT_SHIFTS);
        let (none, mask, align) = (s.m.undef(s.t.i32), s.m.i8(1), s.m.i32(4));
        let ty = s.t.res_ret;
        s.op(
            b,
            "rawBufferLoad.f32",
            Attr::ReadOnly,
            ty,
            139,
            &[handle, at, none, mask, align],
        )
    }

    fn inst_of(v: V) -> u32 {
        match v {
            V::Inst(i) => i,
            _ => panic!("not an instruction"),
        }
    }

    fn mesh_shell() -> Shader {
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
        s
    }

    fn early_out_mesh() -> (Shader, u32) {
        let mut s = mesh_shell();
        let b = s.entry;
        let (void, i32t) = (s.t.void, s.t.i32);
        let tid = s.op(
            b,
            "flattenedThreadIdInGroup.i32",
            Attr::ReadNone,
            i32t,
            96,
            &[],
        );
        let count = s.m.i32(128);
        s.op(
            b,
            "setMeshOutputCounts",
            Attr::NoUnwind,
            void,
            168,
            &[count, count],
        );
        let limit = s.m.i32(100);
        let inside = s.m.cmp(b, pred::IULT, tid, limit);
        let cont = s.m.new_block();
        let done = s.m.new_block();
        s.m.terminate(b, Term::CondBr(inside, cont, done));
        s.m.terminate(done, Term::Ret);
        let sixteen = s.m.i32(16);
        let four = s.m.i32(4);
        let offset = s.m.bin(cont, Bin::Shl, sixteen, four);
        let shared = row_read(&mut s, cont, offset);
        let _ = s.m.extract(cont, shared, 0);
        let z = s.m.i32(0);
        s.op(
            cont,
            "emitIndices",
            Attr::NoUnwind,
            void,
            169,
            &[tid, z, z, z],
        );
        s.m.terminate(cont, Term::Ret);
        (s, inst_of(shared))
    }

    fn folded_mesh() -> Folded {
        let mut s = mesh_shell();
        let b = s.entry;
        let (void, i32t) = (s.t.void, s.t.i32);
        let tid = s.op(
            b,
            "flattenedThreadIdInGroup.i32",
            Attr::ReadNone,
            i32t,
            96,
            &[],
        );
        let count = s.m.i32(128);
        s.op(
            b,
            "setMeshOutputCounts",
            Attr::NoUnwind,
            void,
            168,
            &[count, count],
        );
        let five = s.m.i32(5);
        let near = s.m.cmp(b, pred::IULT, tid, five);
        let side = s.m.new_block();
        let join = s.m.new_block();
        s.m.terminate(b, Term::CondBr(near, side, join));
        let at_side = s.m.i32(32);
        let guarded = row_read(&mut s, side, at_side);
        s.m.terminate(side, Term::Br(join));
        let sixteen = s.m.i32(16);
        let four = s.m.i32(4);
        let offset = s.m.bin(join, Bin::Shl, sixteen, four);
        let shared = row_read(&mut s, join, offset);
        let per_lane = row_read(&mut s, join, tid);
        let k = s.m.i32(7);
        let lane_read = s.op(
            join,
            "waveReadLaneFirst.i32",
            Attr::NoUnwind,
            i32t,
            118,
            &[k],
        );
        let z = s.m.i32(0);
        let x = s.m.extract(join, shared, 0);
        let y = s.m.extract(join, per_lane, 0);
        let _ = s.m.extract(side, guarded, 0);
        let _ = s.m.bin(join, Bin::Add, x, y);
        s.op(
            join,
            "emitIndices",
            Attr::NoUnwind,
            void,
            169,
            &[tid, z, z, z],
        );
        s.m.terminate(join, Term::Ret);
        Folded {
            s,
            shared: inst_of(shared),
            guarded: inst_of(guarded),
            per_lane: inst_of(per_lane),
            lane_read: inst_of(lane_read),
        }
    }

    fn in_entry(s: &Shader, i: u32) -> bool {
        s.m.blocks[0].body.contains(&i)
    }

    #[test]
    fn w14_mesh_fold_v2_hoists_only_every_iteration_lane_free_reads() {
        use crate::emit::lower::TEST_HOST_WAVE32;
        struct ResetWave(Option<bool>);
        impl Drop for ResetWave {
            fn drop(&mut self) {
                TEST_HOST_WAVE32.set(self.0);
            }
        }
        let _guard = ResetWave(TEST_HOST_WAVE32.replace(Some(true)));

        let mut v1 = folded_mesh();
        assert!(with_w14_mesh_workgroup_fold(true, || {
            with_w14_mesh_workgroup_fold_v2(false, || v1.s.try_fold_mesh_wave32(FOLD))
        }));
        for i in [v1.shared, v1.guarded, v1.per_lane, v1.lane_read] {
            assert!(!in_entry(&v1.s, i), "v1 keeps reads in the loop");
        }

        let mut v2_alone = folded_mesh();
        assert!(!with_w14_mesh_workgroup_fold(false, || {
            with_w14_mesh_workgroup_fold_v2(true, || v2_alone.s.try_fold_mesh_wave32(FOLD))
        }));
        assert_eq!(v2_alone.s.threads, Some([128, 1, 1]));

        let mut v2 = folded_mesh();
        assert!(with_w14_mesh_workgroup_fold(true, || {
            with_w14_mesh_workgroup_fold_v2(true, || v2.s.try_fold_mesh_wave32(FOLD))
        }));
        assert_eq!(v2.s.threads, Some([32, 1, 1]));
        assert!(v2.s.m.well_formed().is_ok());
        assert!(
            in_entry(&v2.s, v2.shared),
            "every-iteration constant-address read moves"
        );
        assert!(
            in_entry(&v2.s, v2.lane_read),
            "lane-free waveReadLaneFirst moves"
        );
        assert!(
            !in_entry(&v2.s, v2.guarded),
            "a read behind a lane guard stays"
        );
        assert!(!in_entry(&v2.s, v2.per_lane), "a per-lane read stays");
        assert!(!v2.s.finish().is_empty());
    }

    #[test]
    fn w14_mesh_fold_v2_never_lifts_a_read_above_an_early_out() {
        use crate::emit::lower::TEST_HOST_WAVE32;
        struct ResetWave(Option<bool>);
        impl Drop for ResetWave {
            fn drop(&mut self) {
                TEST_HOST_WAVE32.set(self.0);
            }
        }
        let _guard = ResetWave(TEST_HOST_WAVE32.replace(Some(true)));

        let (mut s, shared) = early_out_mesh();
        assert!(with_w14_mesh_workgroup_fold(true, || {
            with_w14_mesh_workgroup_fold_v2(true, || s.try_fold_mesh_wave32(FOLD))
        }));
        assert!(s.m.well_formed().is_ok());
        assert!(
            !in_entry(&s, shared),
            "a read below an early out stays inside the loop"
        );
    }

    /// Folds `s` the way the game's programs are, with one part of it off if `off` names it.
    fn fold_as_in_play(s: &mut Shader, off: &'static str) -> bool {
        use crate::emit::bitcode::mesh_fold::TEST_OFF;
        use crate::emit::lower::TEST_HOST_WAVE32;
        use crate::emit::with_e3_mesh_fold_dyn;
        struct Back(Option<bool>);
        impl Drop for Back {
            fn drop(&mut self) {
                TEST_HOST_WAVE32.set(self.0);
                TEST_OFF.set("");
            }
        }
        let _back = Back(TEST_HOST_WAVE32.replace(Some(true)));
        TEST_OFF.set(off);
        with_e3_mesh_fold_dyn(true, || {
            with_w14_mesh_workgroup_fold(true, || {
                with_w14_mesh_workgroup_fold_v2(true, || s.try_fold_mesh_wave32(FOLD))
            })
        })
    }

    /// Whether `i` is in the folded passes, and so done up to four times.
    fn in_the_passes(s: &Shader, i: u32) -> bool {
        let b = s.m.blocks.iter().position(|b| b.body.contains(&i)).expect("it is somewhere");
        s.m.between(b, usize::MAX).contains(&b)
    }

    fn lane_number(s: &mut Shader) -> V {
        let (b, ty) = (s.entry, s.t.i32);
        s.op(b, "flattenedThreadIdInGroup.i32", Attr::ReadNone, ty, 96, &[])
    }

    /// The first word of the row at `at`, as a whole number, and the read itself.
    fn word(s: &mut Shader, b: usize, at: V) -> (V, u32) {
        let row = row_read(s, b, at);
        let (x, ty) = (s.m.extract(b, row, 0), s.t.i32);
        (s.m.cast(b, Cast::Bitcast, x, ty), inst_of(row))
    }

    fn give_counts(s: &mut Shader, b: usize, n: V) {
        let (most, void) = (s.m.i32(128), s.t.void);
        let fits = s.m.cmp(b, pred::IULT, n, most);
        let n = s.m.select(b, fits, n, most);
        s.op(b, "setMeshOutputCounts", Attr::NoUnwind, void, 168, &[n, n]);
    }

    fn give_triangle(s: &mut Shader, b: usize, lane: V, corner: V) {
        let void = s.t.void;
        s.op(b, "emitIndices", Attr::NoUnwind, void, 169, &[lane, corner, corner, corner]);
    }

    #[test]
    fn what_every_group_works_out_is_done_once_in_front_of_the_passes() {
        struct Reads {
            s: Shader,
            first: u32,
            further: u32,
            made: u32,
            behind_a_choice: u32,
            behind_few: u32,
            behind_a_shift: u32,
            own: u32,
        }
        // A group of as many vertices as a row says, each of which reads what is the same for all
        // behind "is this lane a vertex", and some of it behind other questions.
        let build = || {
            let mut s = mesh_shell();
            let (e, ty) = (s.entry, s.t.i32);
            let lane = lane_number(&mut s);
            let at: Vec<V> = (0..8).map(|n| s.m.i32(n * 16)).collect();
            let (given, _) = word(&mut s, e, at[0]);
            let (low, one, five) = (s.m.i32(127), s.m.i32(1), s.m.i32(5));
            let n = s.m.bin(e, Bin::And, given, low);
            let n = s.m.bin(e, Bin::Add, n, one);
            give_counts(&mut s, e, n);
            let z = s.m.i32(0);
            let group = s.op(e, "groupId.i32", Attr::ReadNone, ty, 94, &[z]);
            let [vertex, side, join, few, next, late, done] = std::array::from_fn(|_| s.m.new_block());
            let is_one = s.m.cmp(e, pred::IULT, lane, n);
            s.m.terminate(e, Term::CondBr(is_one, vertex, done));
            let (a, first) = word(&mut s, vertex, at[1]);
            let made = s.m.bin(vertex, Bin::Mul, a, five);
            let chosen = s.m.cmp(vertex, pred::EQ, group, z);
            s.m.terminate(vertex, Term::CondBr(chosen, side, join));
            let (_, behind_a_choice) = word(&mut s, side, at[2]);
            s.m.terminate(side, Term::Br(join));
            let (b, further) = word(&mut s, join, at[3]);
            let here = s.m.bin(join, Bin::Shl, lane, five);
            let (c, own) = word(&mut s, join, here);
            let some = s.m.cmp(join, pred::IULT, lane, five);
            s.m.terminate(join, Term::CondBr(some, few, next));
            let (_, behind_few) = word(&mut s, few, at[4]);
            s.m.terminate(few, Term::Br(next));
            let shifted = s.m.bin(next, Bin::Add, lane, five);
            let low = s.m.cmp(next, pred::IULT, shifted, n);
            s.m.terminate(next, Term::CondBr(low, late, done));
            let (_, behind_a_shift) = word(&mut s, late, at[5]);
            s.m.terminate(late, Term::Br(done));
            let corner = s.m.phi(done, ty);
            let sum = s.m.bin(next, Bin::Add, made, b);
            let sum = s.m.bin(next, Bin::Add, sum, c);
            s.m.set_phi(corner, vec![(z, e), (sum, next), (sum, late)]);
            give_triangle(&mut s, done, lane, corner);
            s.m.terminate(done, Term::Ret);
            let made = inst_of(made);
            Reads { s, first, further, made, behind_a_choice, behind_few, behind_a_shift, own }
        };

        let mut r = build();
        assert!(fold_as_in_play(&mut r.s, ""));
        assert_eq!(r.s.threads, Some([32, 1, 1]));
        assert!(r.s.m.well_formed().is_ok(), "{:?}", r.s.m.well_formed().err());
        for (i, what) in [(r.first, "first read"), (r.further, "further read"), (r.made, "what is made of one")] {
            assert!(!in_the_passes(&r.s, i), "{what}: once is enough");
        }
        for (i, what) in [
            (r.behind_a_choice, "behind a choice of the group"),
            (r.behind_few, "for the first five lanes"),
            (r.behind_a_shift, "where the first lane may not get"),
            (r.own, "at a place of its own"),
        ] {
            assert!(in_the_passes(&r.s, i), "{what}: stays");
        }
        assert!(!r.s.finish().is_empty());

        let mut off = build();
        assert!(fold_as_in_play(&mut off.s, "MESH-FOLD-COMMON"));
        for i in [off.first, off.further, off.made] {
            assert!(in_the_passes(&off.s, i), "turned off: as before");
        }
    }

    #[test]
    fn what_is_done_once_leaves_registers_for_the_passes() {
        let mut s = mesh_shell();
        let (e, ty) = (s.entry, s.t.i32);
        let lane = lane_number(&mut s);
        let z = s.m.i32(0);
        let (n, _) = word(&mut s, e, z);
        give_counts(&mut s, e, n);
        let (vertex, done) = (s.m.new_block(), s.m.new_block());
        let is_one = s.m.cmp(e, pred::IULT, lane, n);
        s.m.terminate(e, Term::CondBr(is_one, vertex, done));
        let (mut sum, mut reads) = (lane, Vec::new());
        for k in 1..=300 {
            let at = s.m.i32(16 * k);
            let (x, read) = word(&mut s, vertex, at);
            sum = s.m.bin(vertex, Bin::Xor, sum, x);
            reads.push(read);
        }
        s.m.terminate(vertex, Term::Br(done));
        let corner = s.m.phi(done, ty);
        s.m.set_phi(corner, vec![(z, e), (sum, vertex)]);
        give_triangle(&mut s, done, lane, corner);
        s.m.terminate(done, Term::Ret);
        assert!(fold_as_in_play(&mut s, ""));
        assert!(s.m.well_formed().is_ok());
        let once = reads.iter().filter(|&&i| !in_the_passes(&s, i)).count();
        assert!((100..super::LIFTED_REGS).contains(&once), "{once} of 300 reads in front");
        assert!(s.m.register_peak() <= super::LIFTED_REGS * super::HALF_REG);
    }

    /// Two things of 64 in one group: each lane looks up how many vertices its own has, one way or
    /// another, and the group has as many as the first one's.
    fn two_things(first_lane: bool) -> (Shader, u32, u32) {
        let mut s = mesh_shell();
        let (e, ty) = (s.entry, s.t.i32);
        let lane = lane_number(&mut s);
        let (six, four, low, z) = (s.m.i32(6), s.m.i32(4), s.m.i32(63), s.m.i32(0));
        let thing = s.m.bin(e, Bin::LShr, lane, six);
        let [one, other, cut, vertex, counts] = std::array::from_fn(|_| s.m.new_block());
        let is_first = s.m.cmp(e, pred::EQ, thing, z);
        s.m.terminate(e, Term::CondBr(is_first, one, other));
        let at = s.m.bin(one, Bin::Shl, thing, four);
        let (a, looked_up) = word(&mut s, one, at);
        s.m.terminate(one, Term::Br(cut));
        let b = s.m.bin(other, Bin::Add, thing, six);
        s.m.terminate(other, Term::Br(cut));
        let own = s.m.phi(cut, ty);
        s.m.set_phi(own, vec![(a, one), (b, other)]);
        let n = if first_lane {
            s.op(cut, "waveReadLaneFirst.i32", Attr::NoUnwind, ty, 118, &[own])
        } else {
            own
        };
        let in_thing = s.m.bin(cut, Bin::And, lane, low);
        let is_one = s.m.cmp(cut, pred::IULT, in_thing, own);
        s.m.terminate(cut, Term::CondBr(is_one, vertex, counts));
        let (x, shared) = word(&mut s, vertex, four);
        let corner = s.m.bin(vertex, Bin::Add, x, lane);
        s.m.terminate(vertex, Term::Br(counts));
        let given = s.m.phi(counts, ty);
        s.m.set_phi(given, vec![(z, cut), (corner, vertex)]);
        give_counts(&mut s, counts, n);
        give_triangle(&mut s, counts, lane, given);
        s.m.terminate(counts, Term::Ret);
        (s, looked_up, shared)
    }

    #[test]
    fn a_group_of_several_things_folds_too() {
        let (mut s, looked_up, shared) = two_things(true);
        assert!(s.m.well_formed().is_ok());
        assert!(fold_as_in_play(&mut s, ""));
        assert_eq!(s.threads, Some([32, 1, 1]));
        assert!(s.m.well_formed().is_ok(), "{:?}", s.m.well_formed().err());
        assert!(in_the_passes(&s, looked_up), "each lane of each pass looks up its own");
        assert!(!in_the_passes(&s, shared), "what is the same for all is read once");
        // One call gives the counts, in front of the passes, and nothing in them is a lane's.
        let calls: Vec<u32> = (0..s.m.blocks.len())
            .flat_map(|b| s.m.blocks[b].body.clone())
            .filter(|&i| s.m.dx_code(i) == Some(168))
            .collect();
        assert_eq!(calls.len(), 1);
        assert!(!in_the_passes(&s, calls[0]));
        let (mut work, mut seen) = (vec![calls[0]], HashSet::default());
        while let Some(i) = work.pop() {
            if seen.insert(i) {
                assert!(!matches!(s.m.dx_code(i), Some(96 | 118)), "the counts are lane 0's");
                for_each_operand(&s.m.insts[i as usize].op, |v| {
                    if let V::Inst(d) = v {
                        work.push(d);
                    }
                });
            }
        }
        assert!(!s.finish().is_empty());
    }

    #[test]
    fn a_group_of_several_things_stays_when_its_counts_are_a_lanes_or_it_is_told_to() {
        for (first_lane, off) in [(false, ""), (true, "MESH-FOLD-SEVERAL")] {
            let (mut s, _, _) = two_things(first_lane);
            assert!(!fold_as_in_play(&mut s, off));
            assert_eq!(s.threads, Some([128, 1, 1]));
            assert!(s.m.well_formed().is_ok());
        }
    }
}

//! A loop's test of its counter against a count less one.

use super::*;

/// `x` where `v` is `x - 1`.
fn less_one(m: &Module, v: V) -> Option<V> {
    let V::Inst(i) = v else { return None };
    match m.insts[i as usize].op {
        Op::Bin(Bin::Add, x, k, _) | Op::Bin(Bin::Add, k, x, _) if m.int_k(k) == Some((32, 0xffff_ffff)) => Some(x),
        Op::Bin(Bin::Sub, x, k, _) if m.int_k(k) == Some((32, 1)) => Some(x),
        _ => None,
    }
}

impl Module {
    /// Asks `count - 1 > i` as `count > i + 1`, where `i` counts the rounds of a loop around the
    /// test: one and the same for every count but 0. There the first one wraps, and the loop would
    /// go round 2^32 times (the title's walk over the cascades of its light probes). The title
    /// always has a cascade; a buffer the host does not have yet reads as none.
    pub(crate) fn ask_count_of_next(&mut self) -> bool {
        // The test's block and instruction, the count, the counter, and whether the count is first.
        let mut asked: Vec<(usize, u32, V, V, bool)> = Vec::new();
        for (b, block) in self.blocks.iter().enumerate() {
            for &id in &block.body {
                let Op::Cmp(pred::IULT | pred::IULE | pred::IUGT | pred::IUGE, l, r) = self.insts[id as usize].op else {
                    continue;
                };
                let joined = |v: V| matches!(v, V::Inst(i) if matches!(self.insts[i as usize].op, Op::Phi(_)));
                match (less_one(self, l), less_one(self, r)) {
                    (Some(count), None) if joined(r) => asked.push((b, id, count, r, true)),
                    (None, Some(count)) if joined(l) => asked.push((b, id, count, l, false)),
                    _ => {}
                }
            }
        }
        if asked.is_empty() {
            return false;
        }
        let tree = self.dominator_tree();
        let loops = self.collect_natural_loops(&tree);
        asked.retain(|&(b, _, _, i, _)| {
            let V::Inst(phi) = i else { return false };
            let Op::Phi(from) = &self.insts[phi as usize].op else { return false };
            let one_more = |v: V| {
                let V::Inst(n) = v else { return false };
                matches!(self.insts[n as usize].op, Op::Bin(Bin::Add, x, k, _) | Op::Bin(Bin::Add, k, x, _)
                    if x == i && self.int_k(k) == Some((32, 1)))
            };
            // (from a start far below the wrap)
            let start = |v: V| matches!(self.int_k(v), Some((32, k)) if k < 1 << 16);
            loops.iter().any(|l| {
                l.in_loop[b]
                    && self.blocks[l.header].phis.contains(&phi)
                    && from.iter().all(|&(v, pred)| if l.in_loop[pred] { one_more(v) } else { start(v) })
            })
        });
        let one = self.i32(1);
        for &(b, id, count, i, first) in &asked {
            let next = self.insts.len() as u32;
            let ty = self.type_of(i);
            self.insts.push(Inst { ty, op: Op::Bin(Bin::Add, i, one, 0) });
            let body = &mut self.blocks[b].body;
            let at = body.iter().position(|&x| x == id).expect("the test's block");
            body.insert(at, next);
            if let Op::Cmp(_, l, r) = &mut self.insts[id as usize].op {
                (*l, *r) = if first { (count, V::Inst(next)) } else { (V::Inst(next), count) };
            }
        }
        !asked.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emit::shader::Shader;

    /// `for (i = start; test; i += step)` over a count from a buffer; returns the test's operands
    /// after the pass, and the count, its `count - 1`, and `i`.
    fn asked(start: u32, step: u32, first: bool, minus: Bin) -> (bool, [V; 2], [V; 3], Shader) {
        let mut s = Shader::new(false);
        let (entry, header, latch, exit) = (s.entry, s.m.new_block(), s.m.new_block(), s.m.new_block());
        let i32t = s.t.i32;
        let one = s.m.i32(1);
        let (from, by) = (s.m.i32(start), s.m.i32(step));
        let count = s.op(entry, "unaryBits.i32", Attr::ReadNone, i32t, 31, &[one]);
        let less = if minus == Bin::Sub {
            s.m.bin(entry, Bin::Sub, count, one)
        } else {
            let k = s.m.i32(u32::MAX);
            s.m.bin(entry, Bin::Add, count, k)
        };
        s.m.terminate(entry, Term::Br(header));
        let i = s.m.phi(header, i32t);
        let test = if first {
            s.m.cmp(header, pred::IUGT, less, i)
        } else {
            s.m.cmp(header, pred::IUGE, i, less)
        };
        let (go, stop) = if first { (latch, exit) } else { (exit, latch) };
        s.m.terminate(header, Term::CondBr(test, go, stop));
        let next = s.m.bin(latch, Bin::Add, i, by);
        s.m.terminate(latch, Term::Br(header));
        s.m.set_phi(i, vec![(from, entry), (next, latch)]);
        s.m.terminate(exit, Term::Ret);
        let changed = s.m.ask_count_of_next();
        s.m.well_formed().expect("well formed");
        let V::Inst(test) = test else { unreachable!() };
        let Op::Cmp(_, l, r) = s.m.insts[test as usize].op else { unreachable!() };
        (changed, [l, r], [count, less, i], s)
    }

    #[test]
    fn a_count_less_one_is_asked_of_the_next_round() {
        for first in [true, false] {
            for minus in [Bin::Add, Bin::Sub] {
                let (changed, [l, r], [count, _, i], s) = asked(0, 1, first, minus);
                assert!(changed, "{first} {minus:?}");
                let (of, next) = if first { (l, r) } else { (r, l) };
                assert_eq!(of, count);
                let V::Inst(next) = next else { panic!("{next:?}") };
                assert!(matches!(s.m.insts[next as usize].op, Op::Bin(Bin::Add, x, k, _) if x == i && s.m.int_k(k) == Some((32, 1))));
            }
        }
    }

    /// A counter that could wrap, or goes by more than one, is left as it is.
    #[test]
    fn another_counter_is_left_alone() {
        for (start, step) in [(u32::MAX, 1), (0, 2)] {
            let (changed, [l, r], [_, less, i], _) = asked(start, step, true, Bin::Add);
            assert!(!changed, "{start:#x} {step}");
            assert_eq!([l, r], [less, i]);
        }
    }
}

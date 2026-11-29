//! Strength reduction and dead code elimination. A basic induction variable `i = i + c` turns `j = i * k` into a
//! running sum `s`, started in the preheader and bumped by `c * k` after each increment; the Mul becomes a Mov. DCE
//! then removes the instructions nothing reads any more.

use std::collections::HashMap;

use crate::analysis::{const_regs, ensure_preheader, for_each_loop, liveness, loop_defs};
use crate::ir::{BOp, Func, Ins, Reg};

pub(crate) fn strength_reduce(f: &mut Func) -> usize {
    let consts = const_regs(f);
    for_each_loop(f, |f, c, lp| {
        let defs = loop_defs(f, &lp.body);
        // basic induction variables: reg -> (step, block, position of the increment)
        let mut ivs: HashMap<Reg, (i64, usize, usize)> = HashMap::new();
        for &b in &lp.body {
            for (k, ins) in f.blocks[b].ins.iter().enumerate() {
                if let Ins::Bin(d, BOp::Add, x, y) = *ins {
                    let other = if x == d {
                        y
                    } else if y == d {
                        x
                    } else {
                        continue;
                    };
                    if defs[&d] == 1 && consts.get(&other).is_some_and(|&s| s > 0) {
                        ivs.insert(d, (consts[&other], b, k));
                    }
                }
            }
        }
        let mut found: Vec<(usize, usize, Reg, Reg, i64)> = vec![]; // block, pos, j, iv, k
        for &b in &lp.body {
            for (k, ins) in f.blocks[b].ins.iter().enumerate() {
                if let Ins::Bin(j, BOp::Mul, x, y) = *ins {
                    if ivs.contains_key(&x) && consts.contains_key(&y) {
                        found.push((b, k, j, x, consts[&y]));
                    } else if ivs.contains_key(&y) && consts.contains_key(&x) {
                        found.push((b, k, j, y, consts[&x]));
                    }
                }
            }
        }
        if found.is_empty() {
            return 0;
        }
        let Some(ph) = ensure_preheader(f, c, lp) else {
            return 0;
        };
        let mut shadow: HashMap<(Reg, i64), Reg> = HashMap::new();
        let mut inserts: Vec<(usize, usize, Ins)> = vec![];
        for &(b, k, j, iv, kv) in &found {
            let s = *shadow.entry((iv, kv)).or_insert_with(|| {
                let (kk, s, dc) = (f.fresh(), f.fresh(), f.fresh());
                let (step, ib, ik) = ivs[&iv];
                f.blocks[ph].ins.extend([
                    Ins::Const(kk, kv),
                    Ins::Bin(s, BOp::Mul, iv, kk),
                    Ins::Const(dc, step * kv),
                ]);
                inserts.push((ib, ik, Ins::Bin(s, BOp::Add, s, dc)));
                s
            });
            f.blocks[b].ins[k] = Ins::Mov(j, s);
        }
        inserts.sort_by_key(|a| std::cmp::Reverse((a.0, a.1)));
        for (b, k, ins) in inserts {
            f.blocks[b].ins.insert(k + 1, ins);
        }
        found.len()
    })
}

// ---------------------------------------------------------------- dead code elimination

/// Removes pure instructions whose result is dead, until nothing changes. Returns how many it removed.
#[allow(clippy::needless_range_loop)] // `b` indexes the blocks and their live-out sets together
pub(crate) fn dce(f: &mut Func) -> usize {
    let mut removed = 0;
    loop {
        let (_, lout) = liveness(f);
        let mut any = false;
        for b in 0..f.blocks.len() {
            let mut live = lout[b].clone();
            live.extend(f.blocks[b].term.uses());
            let mut keep = vec![true; f.blocks[b].ins.len()];
            for (k, ins) in f.blocks[b].ins.iter().enumerate().rev() {
                if let Some(d) = ins.def() {
                    if ins.is_pure() && !live.contains(&d) {
                        keep[k] = false;
                        continue;
                    }
                    live.remove(&d);
                }
                live.extend(ins.uses());
            }
            let mut it = keep.iter();
            let before = f.blocks[b].ins.len();
            f.blocks[b].ins.retain(|_| *it.next().unwrap());
            let gone = before - f.blocks[b].ins.len();
            removed += gone;
            any |= gone > 0;
        }
        if !any {
            return removed;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::front::{E, S, lower};
    use crate::interp::{Outcome, interp};
    use crate::ir::{ALEN, BOp, NARR};

    /// `for v8 in 0..v0 { body }`, lowered.
    fn counted(body: Vec<S>) -> Func {
        lower(&[S::For {
            iv: 8,
            lo: 0,
            hi: E::V(0),
            step: 1,
            body,
        }])
    }

    /// Runs `f` with `v0 = n` and arrays holding `i * (a + 1)`.
    fn run(f: &Func, n: i64) -> Outcome {
        let mut regs = vec![0; 8];
        regs[0] = n;
        let mem: Vec<Vec<i64>> = (0..NARR as i64)
            .map(|a| (0..ALEN).map(|i| i * (a + 1)).collect())
            .collect();
        interp(f, &regs, &mem).0
    }

    fn muls(f: &Func) -> usize {
        f.blocks
            .iter()
            .flat_map(|b| &b.ins)
            .filter(|i| matches!(i, Ins::Bin(_, BOp::Mul, ..)))
            .count()
    }

    #[test]
    fn a_multiply_by_the_counter_becomes_a_running_sum() {
        // for i in 0..n { v2 = v2 + i * 4 }
        let body = vec![S::Assign(
            2,
            E::Bin(
                BOp::Add,
                Box::new(E::V(2)),
                Box::new(E::Bin(BOp::Mul, Box::new(E::V(8)), Box::new(E::C(4)))),
            ),
        )];
        let f0 = counted(body);
        let mut f = f0.clone();
        assert_eq!(strength_reduce(&mut f), 1);
        dce(&mut f);
        // the only Mul left runs once, in the preheader: at n = 8 the weighted cost drops
        let regs = [8, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!((muls(&f0), muls(&f)), (1, 1));
        assert!(interp(&f, &regs, &[]).0 == interp(&f0, &regs, &[]).0);
        assert!(interp(&f, &regs, &[]).2 < interp(&f0, &regs, &[]).2);
        for n in 0..8 {
            assert_eq!(run(&f0, n), run(&f, n), "n = {n}");
        }
    }

    #[test]
    fn dce_removes_a_pure_value_nobody_reads_and_keeps_stores() {
        let body = vec![S::Assign(5, E::C(9)), S::Store(0, E::V(8), false, E::C(1))];
        let mut f = counted(body);
        assert!(dce(&mut f) >= 1);
        assert!(
            f.blocks
                .iter()
                .flat_map(|b| &b.ins)
                .any(|i| matches!(i, Ins::Store(..)))
        );
    }
}

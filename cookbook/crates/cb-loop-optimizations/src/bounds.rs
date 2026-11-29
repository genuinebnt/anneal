//! Bounds-check hoisting. A `Check(i + c)` that runs on every iteration of a counted loop with step 1, before the
//! increment, becomes one `CheckRange` in the preheader. The trap then fires before the loop's earlier side effects:
//! imprecise exceptions, the trade JIT compilers make too.

use std::collections::BTreeSet;

use crate::analysis::{const_regs, ensure_preheader, for_each_loop, loop_defs};
use crate::ir::{BOp, Func, Ins, Term};

pub(crate) fn hoist_checks(f: &mut Func) -> usize {
    let consts = const_regs(f);
    for_each_loop(f, |f, c, lp| {
        let h = lp.header;
        if lp.latches.len() != 1 || h == 0 {
            return 0;
        }
        let latch = lp.latches[0];
        let Some(&Ins::Bin(cmp, BOp::Lt, i, n)) = f.blocks[h].ins.last() else {
            return 0;
        };
        match f.blocks[h].term {
            Term::Br(cc, t, x) if cc == cmp && lp.body.contains(&t) && !lp.body.contains(&x) => {}
            _ => return 0,
        }
        let defs = loop_defs(f, &lp.body);
        if defs.contains_key(&n) || defs.get(&i) != Some(&1) {
            return 0;
        }
        let inc = f.blocks[latch].ins.iter().position(|ins| match *ins {
            Ins::Bin(d, BOp::Add, p, q) if d == i && (p == i || q == i) => {
                consts.get(if p == i { &q } else { &p }) == Some(&1)
            }
            _ => false,
        });
        let Some(ip) = inc else { return 0 };
        let mut hits: Vec<(usize, usize, usize, i64)> = vec![]; // block, pos, array, offset
        for &b in &lp.body {
            if b == h || !c.dominates(b, latch) {
                continue;
            }
            for (k, ins) in f.blocks[b].ins.iter().enumerate() {
                let Ins::Check(idx, arr) = *ins else { continue };
                if b == latch && k >= ip {
                    continue; // after the increment: i has already moved past n-1
                }
                let off = if idx == i {
                    Some(0)
                } else if defs.get(&idx) == Some(&1) {
                    f.blocks[b].ins[..k].iter().find_map(|d| match *d {
                        Ins::Bin(r, BOp::Add, p, q) if r == idx && (p == i || q == i) => {
                            consts.get(if p == i { &q } else { &p }).copied()
                        }
                        _ => None,
                    })
                } else {
                    None
                };
                if let Some(off) = off {
                    hits.push((b, k, arr, off));
                }
            }
        }
        if hits.is_empty() {
            return 0;
        }
        let Some(ph) = ensure_preheader(f, c, lp) else {
            return 0;
        };
        let wanted: BTreeSet<(usize, i64)> = hits.iter().map(|&(_, _, a, o)| (a, o)).collect();
        hits.sort_by_key(|a| std::cmp::Reverse((a.0, a.1)));
        for &(b, k, ..) in &hits {
            f.blocks[b].ins.remove(k);
        }
        for (arr, off) in wanted {
            if off == 0 {
                f.blocks[ph].ins.push(Ins::CheckRange(i, n, arr));
            } else {
                let (kk, lo, hi) = (f.fresh(), f.fresh(), f.fresh());
                f.blocks[ph].ins.extend([
                    Ins::Const(kk, off),
                    Ins::Bin(lo, BOp::Add, i, kk),
                    Ins::Bin(hi, BOp::Add, n, kk),
                    Ins::CheckRange(lo, hi, arr),
                ]);
            }
        }
        hits.len()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::front::{E, S, lower};
    use crate::interp::{Fail, Outcome, interp};
    use crate::ir::{ALEN, NARR};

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

    #[test]
    fn the_check_in_a_counted_loop_becomes_one_range_check() {
        let f0 = counted(vec![S::Store(0, E::V(8), false, E::C(7))]);
        let mut f = f0.clone();
        assert_eq!(hoist_checks(&mut f), 1);
        let kinds = |f: &Func, range: bool| {
            f.blocks
                .iter()
                .flat_map(|b| &b.ins)
                .filter(|i| {
                    matches!(i, Ins::CheckRange(..)) == range
                        && matches!(i, Ins::Check(..) | Ins::CheckRange(..))
                })
                .count()
        };
        assert_eq!((kinds(&f, false), kinds(&f, true)), (0, 1));
        assert!(run(&f0, ALEN).is_ok() && run(&f, ALEN).is_ok());
    }

    #[test]
    fn a_trap_stays_a_trap_but_fires_before_the_loop() {
        let f0 = counted(vec![S::Store(0, E::V(8), false, E::C(7))]);
        let mut f = f0.clone();
        hoist_checks(&mut f);
        assert_eq!(run(&f0, ALEN + 1), Err(Fail::Trap));
        assert_eq!(run(&f, ALEN + 1), Err(Fail::Trap));
    }
}

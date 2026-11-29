//! Unrolling by four WITH a remainder loop, for the shape `H: c = i < n; br c, B, X; B: ...; i += step; jmp H`. The
//! fast loop tests `i + 3*step < n` and runs four bodies back to back; the original loop stays behind for the last
//! iterations, so the trip count need not divide by four.

use crate::analysis::{const_regs, for_each_loop, liveness, loop_defs};
use crate::ir::{BOp, Block, Func, Ins, Term};

const UNROLL: usize = 4;
pub(crate) fn unroll(f: &mut Func) -> usize {
    let consts = const_regs(f);
    for_each_loop(f, |f, c, lp| {
        if lp.body.len() != 2 || lp.header == 0 {
            return 0;
        }
        let h = lp.header;
        let b = *lp.body.iter().find(|&&x| x != h).unwrap();
        let (livein, _) = liveness(f);
        let [Ins::Bin(cmp, BOp::Lt, i, n)] = f.blocks[h].ins[..] else {
            return 0;
        };
        let Term::Br(cc, t, x) = f.blocks[h].term else {
            return 0;
        };
        // the fast loop never writes `cmp`, so neither the body nor the code after the loop may read the header's value
        if cc != cmp
            || t != b
            || lp.body.contains(&x)
            || f.blocks[b].term != Term::Jmp(h)
            || livein[x].contains(&cmp)
            || livein[b].contains(&cmp)
        {
            return 0;
        }
        let defs = loop_defs(f, &lp.body);
        if defs.contains_key(&n) || defs.get(&i) != Some(&1) || defs.get(&cmp) != Some(&1) {
            return 0;
        }
        let step = f.blocks[b].ins.iter().find_map(|ins| match *ins {
            Ins::Bin(d, BOp::Add, p, q) if d == i && (p == i || q == i) => {
                consts.get(if p == i { &q } else { &p }).copied()
            }
            _ => None,
        });
        let Some(step) = step.filter(|s| *s > 0) else {
            return 0;
        };
        let (kr, t1, c2) = (f.fresh(), f.fresh(), f.fresh());
        let body = f.blocks[b].ins.clone();
        let h2 = f.blocks.len();
        let b2 = h2 + 1;
        f.blocks.push(Block {
            ins: vec![
                Ins::Const(kr, (UNROLL as i64 - 1) * step),
                Ins::Bin(t1, BOp::Add, i, kr),
                Ins::Bin(c2, BOp::Lt, t1, n),
            ],
            term: Term::Br(c2, b2, h),
        });
        f.blocks.push(Block {
            ins: body.repeat(UNROLL),
            term: Term::Jmp(h2),
        });
        for &p in c.preds[h].iter().filter(|p| !lp.body.contains(p)) {
            f.blocks[p].term.retarget(h, h2);
        }
        1
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::front::{E, S, lower};
    use crate::interp::{Outcome, interp};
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
    fn the_remainder_loop_handles_every_trip_count() {
        let f0 = counted(vec![S::Store(1, E::V(8), true, E::V(8))]);
        let mut f = f0.clone();
        assert_eq!(unroll(&mut f), 1);
        for n in 0..=13 {
            assert_eq!(
                run(&f0, n),
                run(&f, n),
                "n = {n}: four at a time, then one at a time"
            );
        }
    }

    #[test]
    fn unrolling_saves_loop_tests() {
        let f0 = counted(vec![S::Store(1, E::V(8), true, E::V(8))]);
        let mut f = f0.clone();
        unroll(&mut f);
        let regs = [12, 0, 0, 0, 0, 0, 0, 0];
        let mem = vec![vec![0; ALEN as usize]; NARR];
        assert!(interp(&f, &regs, &mem).1 < interp(&f0, &regs, &mem).1);
    }
}

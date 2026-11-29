//! The interpreter, the oracle every pass is checked against. It counts dynamic instructions and their weighted
//! cost, and tells a trap (a failed `Check`) from undefined behaviour (an unchecked access out of range) and from
//! running out of fuel.

use crate::ir::{ALEN, BOp, FUEL, Func, Ins, Term};

#[derive(Debug, PartialEq, Clone)]
pub(crate) enum Fail {
    Trap,
    Ub,
    Fuel,
}
#[derive(Debug, PartialEq, Clone)]
pub(crate) struct Done {
    ret: i64,
    mem: Vec<Vec<i64>>,
}
pub(crate) type Outcome = Result<Done, Fail>;
fn bin(op: BOp, a: i64, b: i64) -> i64 {
    match op {
        BOp::Add => a.wrapping_add(b),
        BOp::Sub => a.wrapping_sub(b),
        BOp::Mul => a.wrapping_mul(b),
        BOp::And => a & b,
        BOp::Lt => (a < b) as i64,
        BOp::Eq => (a == b) as i64,
    }
}
pub(crate) fn interp(f: &Func, init: &[i64], mem0: &[Vec<i64>]) -> (Outcome, u64, u64) {
    let mut regs = vec![0i64; f.nregs];
    regs[..init.len()].copy_from_slice(init);
    let mut mem = mem0.to_vec();
    let (mut n, mut cost, mut b) = (0u64, 0u64, 0usize);
    loop {
        for ins in &f.blocks[b].ins {
            n += 1;
            cost += ins.cost();
            if n > FUEL {
                return (Err(Fail::Fuel), n, cost);
            }
            let inb = |i: i64| (0..ALEN).contains(&i);
            match *ins {
                Ins::Const(d, c) => regs[d] = c,
                Ins::Bin(d, op, a, c) => regs[d] = bin(op, regs[a], regs[c]),
                Ins::Mov(d, a) => regs[d] = regs[a],
                Ins::Load(d, a, i) => {
                    if !inb(regs[i]) {
                        return (Err(Fail::Ub), n, cost);
                    }
                    regs[d] = mem[a][regs[i] as usize];
                }
                Ins::Store(a, i, v) => {
                    if !inb(regs[i]) {
                        return (Err(Fail::Ub), n, cost);
                    }
                    mem[a][regs[i] as usize] = regs[v];
                }
                Ins::Check(i, _) => {
                    if !inb(regs[i]) {
                        return (Err(Fail::Trap), n, cost);
                    }
                }
                Ins::CheckRange(l, h, _) => {
                    if regs[l] < regs[h] && !(inb(regs[l]) && inb(regs[h] - 1)) {
                        return (Err(Fail::Trap), n, cost);
                    }
                }
            }
        }
        n += 1;
        cost += 1;
        match f.blocks[b].term {
            Term::Jmp(t) => b = t,
            Term::Br(c, t, e) => b = if regs[c] != 0 { t } else { e },
            Term::Ret(r) => return (Ok(Done { ret: regs[r], mem }), n, cost),
        }
    }
}
/// Traps compare equal regardless of memory (imprecise exceptions); everything else must match exactly.
pub(crate) fn same(a: &Outcome, b: &Outcome) -> bool {
    match (a, b) {
        (Err(Fail::Trap), Err(Fail::Trap)) => true,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{Block, NARR};

    fn func(ins: Vec<Ins>) -> Func {
        Func {
            blocks: vec![Block {
                ins,
                term: Term::Ret(0),
            }],
            nregs: 2,
        }
    }

    #[test]
    fn a_failed_check_traps_but_an_unchecked_access_is_undefined() {
        let mem = vec![vec![0; ALEN as usize]; NARR];
        let checked = func(vec![Ins::Const(1, ALEN), Ins::Check(1, 0)]);
        let unchecked = func(vec![Ins::Const(1, ALEN), Ins::Load(0, 0, 1)]);
        assert_eq!(interp(&checked, &[], &mem).0, Err(Fail::Trap));
        assert_eq!(interp(&unchecked, &[], &mem).0, Err(Fail::Ub));
    }

    #[test]
    fn traps_are_equal_whatever_the_memory_but_results_must_match() {
        assert!(same(&Err(Fail::Trap), &Err(Fail::Trap)));
        let a = Ok(Done {
            ret: 1,
            mem: vec![vec![0]],
        });
        let b = Ok(Done {
            ret: 1,
            mem: vec![vec![1]],
        });
        assert!(!same(&a, &b));
    }

    #[test]
    fn a_multiply_costs_three_and_a_terminator_one() {
        let f = func(vec![Ins::Bin(0, BOp::Mul, 0, 1)]);
        let (_, n, cost) = interp(&f, &[2, 3], &[]);
        assert_eq!((n, cost), (2, 4));
    }
}

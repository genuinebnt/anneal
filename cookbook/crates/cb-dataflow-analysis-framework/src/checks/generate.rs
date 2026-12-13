//! Random CFGs (with loops, unreachable blocks and saturating arithmetic) and the `ladder` CFG with nested back
//! edges that makes the worklist order visible.

use crate::framework::Rng;
use crate::ir::{Block, Cfg, Instr, NV, Op, Opnd, Term};

fn random_opnd(rng: &mut Rng) -> Opnd {
    if rng.chance(70) {
        Opnd::V(rng.below(NV as u64) as usize)
    } else {
        Opnd::I(rng.range(-2, 3))
    }
}
fn random_instr(rng: &mut Rng) -> Instr {
    let d = rng.below(NV as u64) as usize;
    match rng.below(20) {
        0..=4 => Instr::Const(d, rng.range(-3, 5)),
        5..=7 => Instr::Copy(d, rng.below(NV as u64) as usize),
        8..=10 => Instr::Input(d),
        _ => {
            let op = [Op::Add, Op::Sub, Op::Mul][rng.below(3) as usize];
            Instr::Bin(d, op, random_opnd(rng), random_opnd(rng))
        }
    }
}
pub(crate) fn random_cfg(rng: &mut Rng) -> Cfg {
    let n = 2 + rng.below(6) as usize;
    let mut blocks = vec![];
    for b in 0..n {
        let instrs = (0..rng.below(4)).map(|_| random_instr(rng)).collect();
        let v = rng.below(NV as u64) as usize;
        let term = if b == n - 1 {
            Term::Ret(v)
        } else {
            match rng.below(10) {
                0..=3 => Term::Jump(b + 1),
                4 => Term::Jump(rng.below(n as u64) as usize),
                5..=7 => Term::Br(v, rng.below(n as u64) as usize, b + 1),
                _ => Term::Br(v, b + 1, rng.below(n as u64) as usize),
            }
        };
        blocks.push(Block { instrs, term });
    }
    Cfg { blocks }
}

/// A long CFG with nested back edges, to make the effect of the worklist order visible.
pub(crate) fn ladder(n: usize) -> Cfg {
    let mut blocks = vec![];
    for b in 0..n {
        let d = b % NV;
        let instrs = vec![
            Instr::Bin(d, Op::Add, Opnd::V((d + 1) % NV), Opnd::I(1)),
            Instr::Copy((d + 2) % NV, d),
        ];
        let term = if b == n - 1 {
            Term::Ret(0)
        } else if b % 4 == 3 {
            Term::Br(d, b + 1, b - 3) // back edge over the last four blocks
        } else {
            Term::Jump(b + 1)
        };
        blocks.push(Block { instrs, term });
    }
    Cfg { blocks }
}

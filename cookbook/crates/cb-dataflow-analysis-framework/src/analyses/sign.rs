//! Sign analysis, analysis 6: forward, over the powerset of {neg, zero, pos}. A tiny abstract interpretation: the abstract
//! operation on sets tries every pair of single signs.

use crate::framework::{Analysis, Rng};
use crate::ir::{Instr, Item, NV, Op, Opnd};

const NEG: u8 = 1;
const ZERO: u8 = 2;
const POS: u8 = 4;
pub(crate) fn sign_bit(k: i64) -> u8 {
    match k.signum() {
        -1 => NEG,
        0 => ZERO,
        _ => POS,
    }
}
fn sign_neg(s: u8) -> u8 {
    (if s & NEG != 0 { POS } else { 0 }) | (s & ZERO) | (if s & POS != 0 { NEG } else { 0 })
}
fn sign_op1(op: Op, a: u8, b: u8) -> u8 {
    match op {
        Op::Add => match (a, b) {
            (ZERO, x) | (x, ZERO) => x,
            (NEG, NEG) => NEG,
            (POS, POS) => POS,
            _ => NEG | ZERO | POS, // opposite signs: anything
        },
        Op::Sub => sign_op1(Op::Add, a, sign_neg(b)),
        Op::Mul => match (a, b) {
            (ZERO, _) | (_, ZERO) => ZERO,
            (x, y) if x == y => POS,
            _ => NEG,
        },
    }
}

/// Lift to sets by trying every pair of single signs (that is the whole "abstract operation" for a finite domain).
fn sign_bin(op: Op, a: u8, b: u8) -> u8 {
    let mut r = 0;
    for x in [NEG, ZERO, POS] {
        for y in [NEG, ZERO, POS] {
            if a & x != 0 && b & y != 0 {
                r |= sign_op1(op, x, y);
            }
        }
    }
    r
}
pub(crate) struct Sign;
pub(crate) type SignEnv = [u8; NV];
fn sign_opnd(f: &SignEnv, o: Opnd) -> u8 {
    match o {
        Opnd::V(v) => f[v],
        Opnd::I(k) => sign_bit(k),
    }
}

impl Analysis for Sign {
    type Fact = SignEnv;
    const FORWARD: bool = true;
    fn name(&self) -> &'static str {
        "sign"
    }
    fn bottom(&self) -> SignEnv {
        [0; NV]
    }
    fn boundary(&self) -> SignEnv {
        [ZERO; NV]
    }
    fn join(&self, a: &SignEnv, b: &SignEnv) -> SignEnv {
        std::array::from_fn(|i| a[i] | b[i])
    }
    fn transfer(&self, it: Item<'_>, _: (usize, usize), f: &SignEnv) -> SignEnv {
        let mut g = *f;
        if let Item::I(i) = it {
            g[i.def()] = match *i {
                Instr::Const(_, k) => sign_bit(k),
                Instr::Copy(_, s) => f[s],
                Instr::Input(_) => NEG | ZERO | POS,
                Instr::Bin(_, op, a, b) => sign_bin(op, sign_opnd(f, a), sign_opnd(f, b)),
            };
        }
        g
    }
    fn arbitrary(&self, rng: &mut Rng) -> SignEnv {
        std::array::from_fn(|_| rng.below(8) as u8)
    }
    fn show(&self, f: &SignEnv) -> String {
        let parts: Vec<String> = f
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let n = (b'a' + i as u8) as char;
                let mut t = String::new();
                if s & NEG != 0 {
                    t.push('-');
                }
                if s & ZERO != 0 {
                    t.push('0');
                }
                if s & POS != 0 {
                    t.push('+');
                }
                format!("{n}:{}", if t.is_empty() { "_".into() } else { t })
            })
            .collect();
        parts.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opposite_signs_can_add_up_to_anything() {
        assert_eq!(sign_bin(Op::Add, POS, NEG), NEG | ZERO | POS);
        assert_eq!(sign_bin(Op::Sub, POS, POS), NEG | ZERO | POS);
        assert_eq!(sign_bin(Op::Sub, POS, NEG), POS);
    }

    #[test]
    fn products_follow_the_rule_of_signs() {
        assert_eq!(sign_bin(Op::Mul, NEG, NEG), POS);
        assert_eq!(sign_bin(Op::Mul, NEG, POS | ZERO), NEG | ZERO);
    }
}

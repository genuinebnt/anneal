//! Constant propagation, analysis 5: forward, with the lattice `Bot < C(k) < Top` for each variable. Not a bit-vector
//! problem: the join of `C(1)` and `C(2)` is `Top`.

use crate::framework::{Analysis, Rng};
use crate::ir::{Instr, Item, NV, Op, Opnd, apply};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Cp {
    Bot,
    C(i64),
    Top,
}
fn cp_join(a: Cp, b: Cp) -> Cp {
    match (a, b) {
        (Cp::Bot, x) | (x, Cp::Bot) => x,
        (Cp::C(x), Cp::C(y)) if x == y => Cp::C(x),
        _ => Cp::Top,
    }
}
fn cp_bin(op: Op, a: Cp, b: Cp) -> Cp {
    match (a, b) {
        (Cp::Bot, _) | (_, Cp::Bot) => Cp::Bot, // strict: no value yet
        (Cp::C(x), Cp::C(y)) => Cp::C(apply(op, x, y)),
        (Cp::C(0), _) | (_, Cp::C(0)) if op == Op::Mul => Cp::C(0), // 0 * unknown is still 0
        _ => Cp::Top,
    }
}
pub(crate) struct ConstProp;
pub(crate) type CpEnv = [Cp; NV];
fn cp_opnd(f: &CpEnv, o: Opnd) -> Cp {
    match o {
        Opnd::V(v) => f[v],
        Opnd::I(k) => Cp::C(k),
    }
}

impl Analysis for ConstProp {
    type Fact = CpEnv;
    const FORWARD: bool = true;
    fn name(&self) -> &'static str {
        "const-prop"
    }
    fn bottom(&self) -> CpEnv {
        [Cp::Bot; NV]
    }
    fn boundary(&self) -> CpEnv {
        [Cp::C(0); NV] // the interpreter zero-initialises variables
    }
    fn join(&self, a: &CpEnv, b: &CpEnv) -> CpEnv {
        std::array::from_fn(|i| cp_join(a[i], b[i]))
    }
    fn transfer(&self, it: Item<'_>, _: (usize, usize), f: &CpEnv) -> CpEnv {
        let mut g = *f;
        if let Item::I(i) = it {
            g[i.def()] = match *i {
                Instr::Const(_, k) => Cp::C(k),
                Instr::Copy(_, s) => f[s],
                Instr::Input(_) => Cp::Top,
                Instr::Bin(_, op, a, b) => cp_bin(op, cp_opnd(f, a), cp_opnd(f, b)),
            };
        }
        g
    }
    fn arbitrary(&self, rng: &mut Rng) -> CpEnv {
        std::array::from_fn(|_| match rng.below(4) {
            0 => Cp::Bot,
            1 => Cp::Top,
            _ => Cp::C(rng.range(-2, 2)),
        })
    }
    fn show(&self, f: &CpEnv) -> String {
        let parts: Vec<String> = f
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let n = (b'a' + i as u8) as char;
                match c {
                    Cp::Bot => format!("{n}=_"),
                    Cp::C(k) => format!("{n}={k}"),
                    Cp::Top => format!("{n}=T"),
                }
            })
            .collect();
        parts.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_different_constants_join_to_top() {
        assert_eq!(cp_join(Cp::C(1), Cp::C(2)), Cp::Top);
        assert_eq!(cp_join(Cp::Bot, Cp::C(2)), Cp::C(2));
        assert_eq!(cp_join(Cp::C(2), Cp::C(2)), Cp::C(2));
    }

    #[test]
    fn zero_times_anything_is_still_zero() {
        assert_eq!(cp_bin(Op::Mul, Cp::C(0), Cp::Top), Cp::C(0));
        assert_eq!(cp_bin(Op::Add, Cp::C(0), Cp::Top), Cp::Top);
        assert_eq!(cp_bin(Op::Mul, Cp::Bot, Cp::C(0)), Cp::Bot);
    }
}

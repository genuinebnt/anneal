//! Analyses 3 and 4: available expressions (forward, must) and very busy expressions (backward, must). Both join by
//! intersection, so bottom is the universal set. They share `ExprInfo`: every expression of the program, one bit each.

use std::collections::HashMap;

use crate::framework::{Analysis, Rng};
use crate::ir::{Cfg, Expr, Instr, Item, NV, Op, Opnd, expr_vars};

pub(crate) struct ExprInfo {
    pub(crate) exprs: Vec<Expr>,
    pub(crate) idx: HashMap<Expr, usize>,
    mentions: [u64; NV],
    universe: u64,
}

impl ExprInfo {
    pub(crate) fn new(cfg: &Cfg) -> Self {
        let exprs = cfg.all_exprs();
        assert!(exprs.len() < 64);
        let mut mentions = [0u64; NV];
        for (i, e) in exprs.iter().enumerate() {
            for v in expr_vars(e) {
                mentions[v] |= 1 << i;
            }
        }
        let idx = exprs.iter().enumerate().map(|(i, e)| (*e, i)).collect();
        let universe = (1u64 << exprs.len()) - 1;
        ExprInfo {
            exprs,
            idx,
            mentions,
            universe,
        }
    }
    fn show(&self, f: u64) -> String {
        let v: Vec<String> = (0..self.exprs.len())
            .filter(|i| f >> i & 1 == 1)
            .map(|i| {
                let (op, a, b) = self.exprs[i];
                let o = |x: Opnd| match x {
                    Opnd::V(v) => ((b'a' + v as u8) as char).to_string(),
                    Opnd::I(k) => k.to_string(),
                };
                let s = match op {
                    Op::Add => "+",
                    Op::Sub => "-",
                    Op::Mul => "*",
                };
                format!("{}{}{}", o(a), s, o(b))
            })
            .collect();
        format!("{{{}}}", v.join(","))
    }
    /// gen/kill of one instruction. The expression is evaluated BEFORE the destination is overwritten.
    fn gen_kill(&self, i: &Instr) -> (u64, u64) {
        let gen_ = i.expr().map_or(0, |e| 1 << self.idx[&e]);
        (gen_, self.mentions[i.def()])
    }
}
pub(crate) struct AvailExprs(pub(crate) ExprInfo);
impl Analysis for AvailExprs {
    type Fact = u64;
    const FORWARD: bool = true;
    fn name(&self) -> &'static str {
        "available-exprs"
    }
    fn bottom(&self) -> u64 {
        self.0.universe
    }
    fn boundary(&self) -> u64 {
        0
    }
    fn join(&self, a: &u64, b: &u64) -> u64 {
        a & b
    }
    fn transfer(&self, it: Item<'_>, _: (usize, usize), f: &u64) -> u64 {
        match it {
            Item::I(i) => {
                let (g, k) = self.0.gen_kill(i);
                (f | g) & !k // evaluate first, then the assignment kills (including `x = x + 1` itself)
            }
            Item::T(_) => *f,
        }
    }
    fn arbitrary(&self, rng: &mut Rng) -> u64 {
        rng.next() & self.0.universe
    }
    fn show(&self, f: &u64) -> String {
        self.0.show(*f)
    }
}
pub(crate) struct VeryBusy(pub(crate) ExprInfo);
impl Analysis for VeryBusy {
    type Fact = u64;
    const FORWARD: bool = false;
    fn name(&self) -> &'static str {
        "very-busy-exprs"
    }
    fn bottom(&self) -> u64 {
        self.0.universe
    }
    fn boundary(&self) -> u64 {
        0
    }
    fn join(&self, a: &u64, b: &u64) -> u64 {
        a & b
    }
    fn transfer(&self, it: Item<'_>, _: (usize, usize), f: &u64) -> u64 {
        match it {
            Item::I(i) => {
                let (g, k) = self.0.gen_kill(i);
                (f & !k) | g // backwards: the assignment happens after the evaluation, so gen wins over its own kill
            }
            Item::T(_) => *f,
        }
    }
    fn arbitrary(&self, rng: &mut Rng) -> u64 {
        rng.next() & self.0.universe
    }
    fn show(&self, f: &u64) -> String {
        self.0.show(*f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::framework::{Order, solve};
    use crate::parser::parse_cfg;

    #[test]
    fn an_assignment_to_an_operand_kills_its_own_expression() {
        // `a = a + 1` evaluates a+1 and then changes a, so a+1 is not available after it
        let cfg = parse_cfg("b0: b = a + 1; a = a + 1; ret b");
        let ae = AvailExprs(ExprInfo::new(&cfg));
        let s = solve(&ae, &cfg, Order::Rpo);
        assert_eq!(ae.show(&s.outs[0]), "{}");
    }

    #[test]
    fn an_expression_on_every_path_ahead_is_very_busy() {
        let cfg = parse_cfg("b0: br c b1 b2\nb1: d = a + b; ret d\nb2: d = a + b; ret c");
        let vb = VeryBusy(ExprInfo::new(&cfg));
        let s = solve(&vb, &cfg, Order::Rpo);
        assert_eq!(vb.show(&s.outs[0]), "{a+b}");
    }
}

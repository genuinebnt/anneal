//! Reaching definitions, analysis 1: forward, may (join is union). Which assignments might have produced the value a variable
//! holds here? Each definition is one bit; bits 0 to 3 stand for the initial values.

use std::collections::HashMap;

use crate::framework::{Analysis, Rng};
use crate::ir::{Cfg, Item, NV};

/// Definition ids: 0..NV are the implicit "initial value" definitions of each variable, then one id per instruction.
pub(crate) struct ReachingDefs {
    pub(crate) id: HashMap<(usize, usize), usize>,
    defs_of: [u64; NV],
    universe: u64,
}

impl ReachingDefs {
    pub(crate) fn new(cfg: &Cfg) -> Self {
        let mut id = HashMap::new();
        let mut defs_of = [0u64; NV];
        for (v, m) in defs_of.iter_mut().enumerate() {
            *m = 1 << v;
        }
        let mut next = NV;
        for (b, blk) in cfg.blocks.iter().enumerate() {
            for (k, i) in blk.instrs.iter().enumerate() {
                id.insert((b, k), next);
                defs_of[i.def()] |= 1 << next;
                next += 1;
            }
        }
        assert!(next <= 64);
        ReachingDefs {
            id,
            defs_of,
            universe: if next == 64 { !0 } else { (1u64 << next) - 1 },
        }
    }
}

impl Analysis for ReachingDefs {
    type Fact = u64;
    const FORWARD: bool = true;
    fn name(&self) -> &'static str {
        "reaching-defs"
    }
    fn bottom(&self) -> u64 {
        0
    }
    fn boundary(&self) -> u64 {
        (1 << NV) - 1
    }
    fn join(&self, a: &u64, b: &u64) -> u64 {
        a | b
    }
    fn transfer(&self, it: Item<'_>, loc: (usize, usize), f: &u64) -> u64 {
        match it {
            Item::I(i) => (f & !self.defs_of[i.def()]) | (1 << self.id[&loc]),
            Item::T(_) => *f,
        }
    }
    fn arbitrary(&self, rng: &mut Rng) -> u64 {
        rng.next() & self.universe
    }
    fn show(&self, f: &u64) -> String {
        let ids: Vec<String> = (0..64)
            .filter(|i| f >> i & 1 == 1)
            .map(|i| format!("d{i}"))
            .collect();
        format!("{{{}}}", ids.join(","))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::framework::{Order, solve};
    use crate::parser::parse_cfg;

    #[test]
    fn a_definition_replaces_the_one_before_it() {
        // d0..d3 are the initial values of a..d; `a = 1` is d4 and `a = 2` is d5
        let cfg = parse_cfg("b0: a = 1; a = 2; ret a");
        let rd = ReachingDefs::new(&cfg);
        let s = solve(&rd, &cfg, Order::Rpo);
        assert_eq!(rd.show(&s.outs[0]), "{d1,d2,d3,d5}");
    }

    #[test]
    fn both_branches_reach_the_join() {
        let cfg = parse_cfg("b0: br b b1 b2\nb1: a = 1; jump b3\nb2: a = 2; jump b3\nb3: ret a");
        let rd = ReachingDefs::new(&cfg);
        let s = solve(&rd, &cfg, Order::Rpo);
        assert_eq!(rd.show(&s.ins[3]), "{d1,d2,d3,d4,d5}");
    }
}

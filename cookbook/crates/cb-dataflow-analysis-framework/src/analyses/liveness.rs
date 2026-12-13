//! Live variables, analysis 2: backward, may (join is union). May this value still be read? The `ignore_term_uses` switch
//! is the deliberately buggy version that the checks must catch.

use crate::framework::{Analysis, Rng};
use crate::ir::{Item, NV, Var};

pub(crate) struct Liveness {
    /// Failure injection: a buggy analysis that forgets terminator uses.
    pub(crate) ignore_term_uses: bool,
}
pub(crate) fn mask(vs: &[Var]) -> u64 {
    vs.iter().fold(0, |m, v| m | 1 << v)
}
fn show_vars(f: u64) -> String {
    let v: Vec<String> = (0..NV)
        .filter(|i| f >> i & 1 == 1)
        .map(|i| ((b'a' + i as u8) as char).to_string())
        .collect();
    format!("{{{}}}", v.join(","))
}

impl Analysis for Liveness {
    type Fact = u64;
    const FORWARD: bool = false;
    fn name(&self) -> &'static str {
        "liveness"
    }
    fn bottom(&self) -> u64 {
        0
    }
    fn boundary(&self) -> u64 {
        0
    }
    fn join(&self, a: &u64, b: &u64) -> u64 {
        a | b
    }
    fn transfer(&self, it: Item<'_>, _: (usize, usize), f: &u64) -> u64 {
        match it {
            Item::I(i) => (f & !(1 << i.def())) | mask(&i.uses()),
            Item::T(t) if self.ignore_term_uses => {
                let _ = t;
                *f
            }
            Item::T(t) => f | mask(&t.uses()),
        }
    }
    fn arbitrary(&self, rng: &mut Rng) -> u64 {
        rng.below(1 << NV)
    }
    fn show(&self, f: &u64) -> String {
        show_vars(*f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::framework::{Order, points, solve};
    use crate::parser::parse_cfg;

    /// The live set just before the branch of `b0: d = input; br d b1 b1`.
    fn live_before_branch(ignore_term_uses: bool) -> String {
        let cfg = parse_cfg("b0: d = input; br d b1 b1\nb1: ret a");
        let live = Liveness { ignore_term_uses };
        let s = solve(&live, &cfg, Order::Rpo);
        show_vars(points(&live, &cfg, 0, &s.ins[0])[1])
    }

    #[test]
    fn a_variable_read_only_by_a_branch_is_live_before_it() {
        assert_eq!(live_before_branch(false), "{a,d}");
    }

    #[test]
    fn the_injected_bug_forgets_terminator_reads() {
        assert_eq!(live_before_branch(true), "{}");
    }
}

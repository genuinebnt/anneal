//! A generator of random, well-scoped programs with nested handlers, state, choice and printing.

use crate::checks::Rng;
use crate::checks::handlers::{all_choices, with_state};
use crate::syntax::{T, parse, show};

pub(crate) struct Gen<'r> {
    pub(crate) rng: &'r mut Rng,
    pub(crate) fresh: usize,
}
#[derive(Clone, Default)]
pub(crate) struct Scope {
    /// integer variables
    pub(crate) ints: Vec<String>,
    /// operations some enclosing handler provides
    pub(crate) ops: Vec<&'static str>,
    pub(crate) state: bool,
    pub(crate) choice: bool,
}
const OPS: [&str; 3] = ["a", "b", "c"];
const SUM: &str = "(rec sum l (match l 0 h t (+ h (sum t)))";
impl Gen<'_> {
    pub(crate) fn name(&mut self, base: &str) -> String {
        self.fresh += 1;
        format!("{base}{}", self.fresh)
    }
    fn leaf(&mut self, s: &Scope) -> String {
        if !s.ints.is_empty() && self.rng.below(2) == 0 {
            s.ints[self.rng.below(s.ints.len())].clone()
        } else {
            self.rng.below(10).to_string()
        }
    }
    /// An expression of type integer.
    pub(crate) fn int(&mut self, s: &Scope, d: usize) -> String {
        if d == 0 {
            return self.leaf(s);
        }
        let d = d - 1;
        match self.rng.below(17) {
            0 => self.leaf(s),
            1 => format!(
                "({} {} {})",
                ["+", "-", "*", "<"][self.rng.below(4)],
                self.int(s, d),
                self.int(s, d)
            ),
            2 => format!(
                "(if {} {} {})",
                self.int(s, d),
                self.int(s, d),
                self.int(s, d)
            ),
            3 => {
                let (x, def) = (self.name("x"), self.int(s, d));
                let mut inner = s.clone();
                inner.ints.push(x.clone());
                format!("(let {x} {def} {})", self.int(&inner, d))
            }
            4 => {
                let x = self.name("x");
                let mut inner = s.clone();
                inner.ints.push(x.clone());
                format!("((fn {x} {}) {})", self.int(&inner, d), self.int(s, d))
            }
            5 => format!("(print {})", self.int(s, d)),
            6..=8 if !s.ops.is_empty() => format!(
                "(perform {} {})",
                s.ops[self.rng.below(s.ops.len())],
                self.int(s, d)
            ),
            9 if s.state => {
                if self.rng.below(2) == 0 {
                    "(perform get 0)".into()
                } else {
                    format!("(perform put {})", self.int(s, d))
                }
            }
            10 if s.choice => {
                if self.rng.below(5) == 0 {
                    "(perform fail 0)".into()
                } else {
                    "(perform choose 0)".into()
                }
            }
            // rarely, an op that may have no handler: all three must fail alike
            11 if self.rng.below(12) == 0 => {
                format!("(perform {} {})", OPS[self.rng.below(3)], self.int(s, d))
            }
            11..=13 => self.handler(s, d),
            14 => {
                let mut inner = s.clone();
                inner.state = true;
                let (body, init) = (self.int(&inner, d), self.rng.below(10));
                format!(
                    "(match {} 0 r st (+ r (* 7 st)))",
                    with_state(&body, init as i64)
                )
            }
            15 => {
                let mut inner = s.clone();
                inner.choice = true;
                format!("{SUM} (sum {}))", all_choices(&self.int(&inner, d)))
            }
            _ => format!("(+ {} {})", self.int(s, d), self.int(s, d)),
        }
    }
    /// A handler for a random subset of OPS with random clause shapes: drop, resume once, resume twice, resume nested.
    pub(crate) fn handler(&mut self, s: &Scope, d: usize) -> String {
        let mut handled: Vec<&'static str> = OPS
            .iter()
            .copied()
            .filter(|_| self.rng.below(2) == 0)
            .collect();
        if handled.is_empty() {
            handled.push(OPS[self.rng.below(3)]);
        }
        let mut inner = s.clone();
        for op in &handled {
            if !inner.ops.contains(op) {
                inner.ops.push(op);
            }
        }
        let body = self.int(&inner, d);
        let x = self.name("r");
        let mut ret_scope = s.clone();
        ret_scope.ints.push(x.clone());
        let mut out = format!(
            "(handle {body} (return {x} {})",
            self.int(&ret_scope, d.min(2))
        );
        for op in handled {
            let (p, k) = (self.name("p"), self.name("k"));
            let mut cs = s.clone(); // a clause runs OUTSIDE its own handler
            cs.ints.push(p.clone());
            let clause_depth = d.min(2);
            let (e1, e2) = (self.int(&cs, clause_depth), self.int(&cs, clause_depth));
            let clause = match self.rng.below(6) {
                0 => e1,
                1 | 2 => format!("({k} {e1})"),
                3 => format!("(+ ({k} {e1}) {e2})"),
                4 => format!("(+ ({k} {e1}) ({k} {e2}))"),
                _ => format!("({k} ({k} {e1}))"),
            };
            out.push_str(&format!(" ({op} {p} {k} {clause})"));
        }
        out.push(')');
        out
    }
}
pub(crate) fn random_program(rng: &mut Rng) -> T {
    let mut g = Gen { rng, fresh: 0 };
    loop {
        let src = g.handler(&Scope::default(), 6);
        let e = parse(&src);
        assert_eq!(parse(&show(&e)), e, "printer and parser round trip");
        if src.matches("perform").count() >= 2 {
            return e;
        }
    }
}

//! The data model: values (integers, and symbols interned above [`SYM`]), terms, atoms, body literals (positive,
//! negated, `!=`), rules with an optional aggregate head, and a whole program.

use std::collections::HashMap;

const SYM: i64 = 1 << 40; // symbols are interned above this offset; plain integers stay themselves

#[derive(Default, Clone)]
pub(crate) struct Interner {
    pub(crate) ids: HashMap<String, i64>,
    names: Vec<String>,
}
impl Interner {
    pub(crate) fn sym(&mut self, s: &str) -> i64 {
        if let Some(&v) = self.ids.get(s) {
            return v;
        }
        let v = SYM + self.names.len() as i64;
        self.names.push(s.to_string());
        self.ids.insert(s.to_string(), v);
        v
    }
    // Turns a value back into its text. No check prints facts by name, but it is what you reach for when you debug
    // one: see the unit test.
    #[allow(dead_code)]
    fn show(&self, v: i64) -> String {
        if v >= SYM {
            self.names[(v - SYM) as usize].clone()
        } else {
            v.to_string()
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Term {
    Var(usize),
    Const(i64),
}
#[derive(Clone, Debug)]
pub(crate) struct Atom {
    pub(crate) pred: String,
    pub(crate) args: Vec<Term>,
}
#[derive(Clone, Debug)]
pub(crate) enum Lit {
    Pos(Atom),
    Neg(Atom),
    Neq(Term, Term),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum AggKind {
    Count,
    Min,
    Max,
    Sum,
}
#[derive(Clone, Debug)]
pub(crate) struct Rule {
    pub(crate) head: Atom,
    pub(crate) agg: Option<(usize, AggKind)>, // head argument position holding the aggregate; that arg's Var is the aggregated variable
    pub(crate) body: Vec<Lit>,
    pub(crate) nvars: usize,
}
#[derive(Clone)]
pub(crate) struct Program {
    pub(crate) rules: Vec<Rule>,
    pub(crate) facts: Vec<(String, Vec<i64>)>,
    pub(crate) query: Option<Atom>,
    pub(crate) names: Interner,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbols_intern_once_above_the_integers() {
        let mut names = Interner::default();
        let a = names.sym("alice");
        assert_eq!(names.sym("alice"), a, "the same text gets the same id");
        assert_ne!(names.sym("bob"), a);
        assert!(a >= SYM);
        assert_eq!(names.show(a), "alice");
        assert_eq!(names.show(7), "7", "plain integers stay themselves");
    }
}

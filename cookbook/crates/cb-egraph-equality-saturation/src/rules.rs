//! Patterns and rewrite rules. In a pattern, `?a` is a variable bound by e-matching.
//!
//! `full_rules` includes associativity and distributivity, which never saturate;
//! `finite_rules` is a subset that cannot grow the e-graph without bound.

use crate::lang::{Op, Sexp, apply, op_of, parse_sexp};

/// A pattern: `?name` is a variable bound by e-matching; everything else is a literal operator.
#[derive(Clone, Debug)]
pub(crate) enum Pat {
    Var(usize),
    Node(Op, Vec<Pat>),
}

fn parse_pat(s: &str, names: &mut Vec<String>) -> Pat {
    fn go(s: &Sexp, names: &mut Vec<String>) -> Pat {
        match s {
            Sexp::Atom(a) if a.starts_with('?') => {
                let i = names.iter().position(|n| n == a).unwrap_or_else(|| {
                    names.push(a.clone());
                    names.len() - 1
                });
                Pat::Var(i)
            }
            Sexp::Atom(a) => Pat::Node(op_of(a), vec![]),
            Sexp::List(l) => {
                let Sexp::Atom(h) = &l[0] else {
                    panic!("head must be an operator")
                };
                Pat::Node(op_of(h), l[1..].iter().map(|k| go(k, names)).collect())
            }
        }
    }
    go(&parse_sexp(s), names)
}

pub(crate) fn eval_pat(p: &Pat, vals: &[i64]) -> i64 {
    match p {
        Pat::Var(i) => vals[*i],
        Pat::Node(op, kids) if kids.is_empty() => match op {
            Op::Num(c) => *c,
            _ => panic!("pattern leaf must be a number"),
        },
        Pat::Node(op, kids) => {
            let args: Vec<i64> = kids.iter().map(|k| eval_pat(k, vals)).collect();
            apply(*op, &args)
        }
    }
}

pub struct Rewrite {
    pub(crate) name: &'static str,
    pub(crate) lhs: Pat,
    pub(crate) rhs: Pat,
    pub(crate) nvars: usize,
}

pub(crate) fn rule(name: &'static str, lhs: &str, rhs: &str) -> Rewrite {
    let mut names = vec![];
    let l = parse_pat(lhs, &mut names);
    let n = names.len();
    let r = parse_pat(rhs, &mut names);
    assert_eq!(
        n,
        names.len(),
        "rhs of {name} uses a variable the lhs does not bind"
    );
    Rewrite {
        name,
        lhs: l,
        rhs: r,
        nvars: n,
    }
}

pub fn full_rules() -> Vec<Rewrite> {
    vec![
        rule("add-comm", "(+ ?a ?b)", "(+ ?b ?a)"),
        rule("mul-comm", "(* ?a ?b)", "(* ?b ?a)"),
        rule("add-assoc", "(+ ?a (+ ?b ?c))", "(+ (+ ?a ?b) ?c)"),
        rule("add-assoc-r", "(+ (+ ?a ?b) ?c)", "(+ ?a (+ ?b ?c))"),
        rule("mul-assoc", "(* ?a (* ?b ?c))", "(* (* ?a ?b) ?c)"),
        rule("mul-assoc-r", "(* (* ?a ?b) ?c)", "(* ?a (* ?b ?c))"),
        rule("distrib", "(* ?a (+ ?b ?c))", "(+ (* ?a ?b) (* ?a ?c))"),
        rule("factor", "(+ (* ?a ?b) (* ?a ?c))", "(* ?a (+ ?b ?c))"),
        rule("add-0", "(+ ?a 0)", "?a"),
        rule("mul-1", "(* ?a 1)", "?a"),
        rule("mul-0", "(* ?a 0)", "0"),
        rule("sub-self", "(- ?a ?a)", "0"),
        rule("sub-def", "(- ?a ?b)", "(+ ?a (* ?b -1))"),
        rule("mul2-shl", "(* ?a 2)", "(<< ?a 1)"),
        rule("shl-add", "(<< ?a 1)", "(+ ?a ?a)"),
        rule("add-mul2", "(+ ?a ?a)", "(* ?a 2)"),
    ]
}

/// A rule set that cannot create unboundedly many classes: no associativity, no distributivity, no sub-def.
pub fn finite_rules() -> Vec<Rewrite> {
    let keep = [
        "add-comm", "mul-comm", "factor", "add-0", "mul-1", "mul-0", "sub-self", "mul2-shl",
        "shl-add", "add-mul2",
    ];
    full_rules()
        .into_iter()
        .filter(|r| keep.contains(&r.name))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[should_panic(expected = "uses a variable the lhs does not bind")]
    fn a_right_hand_side_may_only_use_bound_variables() {
        rule("bad", "(+ ?a 0)", "?b");
    }

    #[test]
    fn a_repeated_variable_is_one_variable() {
        let r = rule("sub-self", "(- ?a ?a)", "0");
        assert_eq!(r.nvars, 1);
    }

    #[test]
    fn the_finite_rules_are_a_subset_without_associativity() {
        let finite: Vec<&str> = finite_rules().iter().map(|r| r.name).collect();
        let full: Vec<&str> = full_rules().iter().map(|r| r.name).collect();
        assert!(finite.iter().all(|n| full.contains(n)));
        assert!(
            !finite
                .iter()
                .any(|n| n.contains("assoc") || *n == "distrib")
        );
    }
}

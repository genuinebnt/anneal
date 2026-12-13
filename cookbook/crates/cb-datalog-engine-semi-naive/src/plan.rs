//! Stage 5: join plans. Greedy: start from the delta atom, then the atom with the most bound columns; filters run as
//! soon as their variables are bound. The bound-column sets of the plans are exactly the indexes the engine builds.

use std::collections::HashSet;

use crate::parser::vars_of;
use crate::program::{Lit, Rule, Term};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Src {
    Full,
    Delta,
    Old,
}
#[derive(Clone, Debug)]
pub(crate) enum StepKind {
    Pos(Src, Vec<usize>), // source range and the BOUND columns (these become the index key)
    Neg,
    Neq,
}
#[derive(Clone, Debug)]
pub(crate) struct Step {
    pub(crate) lit: usize,
    pub(crate) kind: StepKind,
}
fn lit_vars(l: &Lit) -> Vec<usize> {
    match l {
        Lit::Pos(a) | Lit::Neg(a) => vars_of(&a.args).collect(),
        Lit::Neq(x, y) => vars_of(&[*x, *y]).collect(),
    }
}
pub(crate) fn make_plan(rule: &Rule, delta_lit: Option<usize>) -> Vec<Step> {
    let src_of = |j: usize| match delta_lit {
        None => Src::Full,
        Some(d) if j == d => Src::Delta,
        Some(d) if j < d => Src::Old,
        Some(_) => Src::Full,
    };
    let mut bound: HashSet<usize> = HashSet::new();
    let mut done = vec![false; rule.body.len()];
    let mut steps = vec![];
    loop {
        // filters first: negation and != fire as soon as all their variables are bound
        for (j, lit) in rule.body.iter().enumerate() {
            if !done[j]
                && !matches!(lit, Lit::Pos(_))
                && lit_vars(lit).iter().all(|v| bound.contains(v))
            {
                done[j] = true;
                steps.push(Step {
                    lit: j,
                    kind: if matches!(lit, Lit::Neg(_)) {
                        StepKind::Neg
                    } else {
                        StepKind::Neq
                    },
                });
            }
        }
        let score = |j: usize| -> usize {
            let Lit::Pos(a) = &rule.body[j] else { return 0 };
            a.args
                .iter()
                .filter(|t| {
                    matches!(t, Term::Const(_)) || matches!(t, Term::Var(v) if bound.contains(v))
                })
                .count()
        };
        let next = match delta_lit {
            Some(d) if !done[d] => Some(d),
            _ => (0..rule.body.len())
                .filter(|&j| !done[j] && matches!(rule.body[j], Lit::Pos(_)))
                .max_by_key(|&j| (score(j), usize::MAX - j)),
        };
        let Some(j) = next else { break };
        let Lit::Pos(a) = &rule.body[j] else {
            unreachable!()
        };
        let cols: Vec<usize> = a
            .args
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                matches!(t, Term::Const(_)) || matches!(t, Term::Var(v) if bound.contains(v))
            })
            .map(|(c, _)| c)
            .collect();
        bound.extend(vars_of(&a.args));
        done[j] = true;
        steps.push(Step {
            lit: j,
            kind: StepKind::Pos(src_of(j), cols),
        });
    }
    assert!(
        done.iter().all(|&d| d),
        "unsafe rule slipped through: a filter never became ground"
    );
    steps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;

    #[test]
    fn the_plan_starts_at_the_delta_atom_and_uses_every_literal_once() {
        let p = parse("e(1,2). q(2,3). p(X,Z) :- e(X,Y), q(Y,Z), X != Z.").unwrap();
        let plan = make_plan(&p.rules[0], Some(1));
        assert_eq!(plan[0].lit, 1);
        assert!(matches!(plan[0].kind, StepKind::Pos(Src::Delta, _)));
        let mut lits: Vec<usize> = plan.iter().map(|s| s.lit).collect();
        lits.sort();
        assert_eq!(lits, [0, 1, 2]);
        // the second atom is joined on its bound column: that is the index it asks for
        assert!(matches!(&plan[1].kind, StepKind::Pos(_, cols) if !cols.is_empty()));
    }
}

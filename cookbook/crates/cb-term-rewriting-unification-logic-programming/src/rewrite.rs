//! Section 2: TERM REWRITING. Matching, innermost normalisation, the lexicographic path order (LPO) that proves an
//! oriented rule terminates, critical pairs (unify a left-hand side with a non-variable subterm of another), and
//! KNUTH-BENDIX COMPLETION: orient equations with the order, add the critical pairs that do not join, interreduce.
//! An equation the order cannot orient (commutativity) is reported as a failure.

use std::collections::HashMap;

use crate::terms::T::{F, V};
use crate::terms::{T, shift, show, vars_of};
use crate::unify::{Sub, apply_full, mgu_robinson, subst1};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Rule {
    pub(crate) l: T,
    pub(crate) r: T,
}
pub(crate) fn matches(p: &T, t: &T, s: &mut Sub) -> bool {
    match (p, t) {
        (V(x), _) => match s.get(x) {
            Some(b) => b == t,
            None => {
                s.insert(*x, t.clone());
                true
            }
        },
        (F(f, ps), F(g, ts)) => {
            f == g && ps.len() == ts.len() && ps.iter().zip(ts).all(|(a, b)| matches(a, b, s))
        }
        _ => false,
    }
}
fn rewrite_step(t: &T, rules: &[Rule]) -> Option<T> {
    if let F(f, args) = t {
        for (i, a) in args.iter().enumerate() {
            if let Some(n) = rewrite_step(a, rules) {
                let mut v = args.clone();
                v[i] = n;
                return Some(F(f.clone(), v)); // innermost first
            }
        }
    }
    for r in rules {
        let mut s = Sub::new();
        if matches(&r.l, t, &mut s) {
            return Some(subst1(&r.r, &s));
        }
    }
    None
}
pub(crate) fn nf(t: &T, rules: &[Rule]) -> T {
    let mut t = t.clone();
    for _ in 0..100_000 {
        match rewrite_step(&t, rules) {
            Some(n) => t = n,
            None => return t,
        }
    }
    panic!("normalisation did not terminate: {}", show(&t));
}
/// Lexicographic path order with a symbol precedence (higher number = bigger symbol).
pub(crate) fn lpo_gt(s: &T, t: &T, prec: &HashMap<String, usize>) -> bool {
    match (s, t) {
        (V(_), _) => false,
        (F(..), V(x)) => {
            let mut vs = vec![];
            vars_of(s, &mut vs);
            vs.contains(x)
        }
        (F(f, ss), F(g, ts)) => {
            if ss.iter().any(|si| si == t || lpo_gt(si, t, prec)) {
                return true;
            }
            let (pf, pg) = (prec[f], prec[g]);
            if pf > pg {
                return ts.iter().all(|tj| lpo_gt(s, tj, prec));
            }
            if pf == pg && ss.len() == ts.len() {
                for (a, b) in ss.iter().zip(ts) {
                    if a != b {
                        return lpo_gt(a, b, prec) && ts.iter().all(|tj| lpo_gt(s, tj, prec));
                    }
                }
            }
            false
        }
    }
}
pub(crate) fn positions(t: &T, here: &mut Vec<usize>, out: &mut Vec<(Vec<usize>, T)>) {
    if let F(_, args) = t {
        out.push((here.clone(), t.clone()));
        for (i, a) in args.iter().enumerate() {
            here.push(i);
            positions(a, here, out);
            here.pop();
        }
    }
}
fn replace_at(t: &T, pos: &[usize], new: &T) -> T {
    match (pos.split_first(), t) {
        (None, _) => new.clone(),
        (Some((i, rest)), F(f, a)) => {
            let mut v = a.clone();
            v[*i] = replace_at(&a[*i], rest, new);
            F(f.clone(), v)
        }
        _ => unreachable!(),
    }
}
fn rename_rule(r: &Rule, off: usize) -> Rule {
    Rule {
        l: shift(&r.l, off),
        r: shift(&r.r, off),
    }
}
/// Critical pairs of r1 overlapped by r2 (r2 renamed apart); the trivial root overlap of a rule with itself is skipped.
fn critical_pairs(r1: &Rule, r2: &Rule, same: bool) -> Vec<(T, T)> {
    let mut v1 = vec![];
    vars_of(&r1.l, &mut v1);
    assert!(
        v1.iter().all(|v| *v < 1000),
        "r1 must not use the ids reserved for the renamed copy of r2"
    );
    let r2 = rename_rule(r2, 1000);
    let mut ps = vec![];
    positions(&r1.l, &mut vec![], &mut ps);
    let mut out = vec![];
    for (pos, sub) in ps {
        if same && pos.is_empty() {
            continue;
        }
        if let Some(s) = mgu_robinson(&sub, &r2.l) {
            out.push((
                apply_full(&r1.r, &s),
                apply_full(&replace_at(&r1.l, &pos, &r2.r), &s),
            ));
        }
    }
    out
}
fn all_critical_pairs(rules: &[Rule]) -> Vec<(T, T)> {
    let mut out = vec![];
    for (i, a) in rules.iter().enumerate() {
        for (j, b) in rules.iter().enumerate() {
            out.extend(critical_pairs(a, b, i == j));
        }
    }
    out
}
pub(crate) fn confluent(rules: &[Rule]) -> bool {
    all_critical_pairs(rules)
        .iter()
        .all(|(a, b)| nf(a, rules) == nf(b, rules))
}
fn reducible_at_any(t: &T, rule: &Rule) -> bool {
    let mut ps = vec![];
    positions(t, &mut vec![], &mut ps);
    ps.iter()
        .any(|(_, sub)| matches(&rule.l, sub, &mut Sub::new()))
}
pub(crate) fn term_size(t: &T) -> usize {
    match t {
        V(_) => 1,
        F(_, a) => 1 + a.iter().map(term_size).sum::<usize>(),
    }
}
/// Knuth-Bendix completion. Err = an equation that the order cannot orient.
/// Two details matter. (1) The SMALLEST pending equation is processed first. This is fair (no equation waits forever, as only finitely many terms
/// are smaller). With a LIFO stack this program did not finish the group axioms within 40 s: it keeps expanding the newest critical pairs.
/// (2) Every stored rule has its variables renumbered to 0..n. `critical_pairs` renames apart with a fixed offset, which is only sound if no rule
/// already uses ids at or above that offset, and terms taken from critical pairs do until renumbered (the assertion there guards this).
pub(crate) fn complete(eqs: &[(T, T)], prec: &HashMap<String, usize>) -> Result<Vec<Rule>, String> {
    let mut rules: Vec<Rule> = vec![];
    let mut todo: Vec<(T, T)> = eqs.to_vec();
    let mut steps = 0;
    while let Some(next) =
        (0..todo.len()).min_by_key(|&i| term_size(&todo[i].0) + term_size(&todo[i].1))
    {
        let (a, b) = todo.swap_remove(next);
        steps += 1;
        if steps > 5000 {
            return Err("gave up after 5000 steps".into());
        }
        let (a, b) = (nf(&a, &rules), nf(&b, &rules));
        if a == b {
            continue;
        }
        let (a, b) = canon_pair(&a, &b);
        let new = if lpo_gt(&a, &b, prec) {
            Rule { l: a, r: b }
        } else if lpo_gt(&b, &a, prec) {
            Rule { l: b, r: a }
        } else {
            return Err(format!("cannot orient {} = {}", show(&a), show(&b)));
        };
        // interreduce: old rules whose left side the new rule can rewrite go back to the equations; others get a reduced right side
        let mut kept = vec![];
        for old in rules.drain(..) {
            if reducible_at_any(&old.l, &new) {
                todo.push((old.l, old.r));
            } else {
                let r = nf(&old.r, std::slice::from_ref(&new));
                kept.push(Rule { l: old.l, r });
            }
        }
        rules = kept;
        rules.push(new.clone());
        for r in rules.clone() {
            todo.extend(critical_pairs(&new, &r, r == new));
            if r != new {
                todo.extend(critical_pairs(&r, &new, false));
            }
        }
    }
    Ok(rules)
}
pub(crate) fn rule_text(r: &Rule) -> String {
    let (l, rhs) = canon_pair(&r.l, &r.r); // canonical naming over both sides jointly
    format!("{} -> {}", show(&l), show(&rhs))
}
pub(crate) fn group_prec() -> HashMap<String, usize> {
    [("i", 3), ("mul", 2), ("e", 1)]
        .iter()
        .map(|(k, v)| (k.to_string(), *v))
        .collect()
}

pub(crate) fn canon_pair(a: &T, b: &T) -> (T, T) {
    let mut vs = vec![];
    vars_of(a, &mut vs);
    vars_of(b, &mut vs);
    let m: Sub = vs.iter().enumerate().map(|(i, v)| (*v, V(i))).collect();
    (subst1(a, &m), subst1(b, &m))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::{parse_one, parse_pair};

    #[test]
    fn lpo_orients_associativity_to_the_right() {
        let (l, r) = parse_pair("mul(mul(X,Y),Z)", "mul(X,mul(Y,Z))");
        let p = group_prec();
        assert!(lpo_gt(&l, &r, &p));
        assert!(!lpo_gt(&r, &l, &p));
    }

    #[test]
    fn normalisation_applies_rules_until_none_matches() {
        let rules = vec![Rule {
            l: parse_one("mul(e,X)"),
            r: parse_one("X"),
        }];
        assert_eq!(show(&nf(&parse_one("mul(e,mul(e,a))"), &rules)), "a");
    }
}

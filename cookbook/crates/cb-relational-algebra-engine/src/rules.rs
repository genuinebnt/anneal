//! The equivalence rules. Each is a function `Plan -> Option<Plan>` that fires at the ROOT of the plan it is given.
//! `optimize` applies a list of them bottom-up until none fires, with fuel so a rule set that cycles cannot hang.

use std::collections::BTreeSet;

use crate::expr::{Expr, Op, and, conj};
use crate::plan::Plan::*;
use crate::plan::{Plan, b, select};
use crate::relation::{Catalog, Schema};

pub(crate) type Rule = fn(&Plan, &Catalog) -> Option<Plan>;

fn schema_names(p: &Plan, cat: &Catalog) -> BTreeSet<String> {
    p.schema(cat).unwrap().into_iter().map(|c| c.0).collect()
}

pub(crate) fn rule_cascade(p: &Plan, _: &Catalog) -> Option<Plan> {
    let Select(Expr::Bin(Op::And, x, y), input) = p else {
        return None;
    };
    Some(select(
        (**x).clone(),
        select((**y).clone(), (**input).clone()),
    ))
}
pub(crate) fn rule_merge(p: &Plan, _: &Catalog) -> Option<Plan> {
    let Select(x, inner) = p else { return None };
    let Select(y, input) = &**inner else {
        return None;
    };
    Some(select(and(x.clone(), y.clone()), (**input).clone()))
}
pub(crate) fn rule_commute_select(p: &Plan, _: &Catalog) -> Option<Plan> {
    let Select(x, inner) = p else { return None };
    let Select(y, input) = &**inner else {
        return None;
    };
    Some(select(y.clone(), select(x.clone(), (**input).clone())))
}
/// sigma_p over a cross / theta / natural join: route each conjunct to the side that has all of its columns.
pub(crate) fn rule_push_select(p: &Plan, cat: &Catalog) -> Option<Plan> {
    let Select(pred, inner) = p else { return None };
    let (l, r) = match &**inner {
        Cross(l, r) | Join(_, l, r) | Natural(l, r) => (l, r),
        _ => return None,
    };
    let (ls, rs) = (schema_names(l, cat), schema_names(r, cat));
    let (mut to_l, mut to_r, mut stay) = (vec![], vec![], vec![]);
    for c in pred.clone().conjuncts() {
        let cs = c.col_set();
        if cs.is_subset(&ls) {
            to_l.push(c);
        } else if cs.is_subset(&rs) {
            to_r.push(c);
        } else {
            stay.push(c);
        }
    }
    if to_l.is_empty() && to_r.is_empty() {
        return None;
    }
    let wrap =
        |es: Vec<Expr>, side: &Plan| conj(es).map_or(side.clone(), |e| select(e, side.clone()));
    let (nl, nr) = (wrap(to_l, l), wrap(to_r, r));
    let joined = match &**inner {
        Cross(..) => Cross(b(nl), b(nr)),
        Join(e, ..) => Join(e.clone(), b(nl), b(nr)),
        _ => Natural(b(nl), b(nr)),
    };
    Some(conj(stay).map_or(joined.clone(), |e| select(e, joined)))
}
pub(crate) fn rule_cross_to_join(p: &Plan, _: &Catalog) -> Option<Plan> {
    let Select(e, inner) = p else { return None };
    let Cross(l, r) = &**inner else { return None };
    Some(Join(e.clone(), l.clone(), r.clone()))
}
pub(crate) fn rule_join_commute(p: &Plan, _: &Catalog) -> Option<Plan> {
    match p {
        Cross(l, r) => Some(Cross(r.clone(), l.clone())),
        Natural(l, r) => Some(Natural(r.clone(), l.clone())),
        Join(e, l, r) => Some(Join(e.clone(), r.clone(), l.clone())),
        _ => None,
    }
}
pub(crate) fn rule_join_assoc(p: &Plan, _: &Catalog) -> Option<Plan> {
    match p {
        Cross(ab, c) => match &**ab {
            Cross(a, bb) => Some(Cross(a.clone(), b(Cross(bb.clone(), c.clone())))),
            _ => None,
        },
        Natural(ab, c) => match &**ab {
            Natural(a, bb) => Some(Natural(a.clone(), b(Natural(bb.clone(), c.clone())))),
            _ => None,
        },
        _ => None,
    }
}
/// pi_A(L |x| R): each input only needs its own wanted columns plus the join columns.
pub(crate) fn rule_push_project(p: &Plan, cat: &Catalog) -> Option<Plan> {
    let Project(want, inner) = p else { return None };
    let (l, r) = match &**inner {
        Cross(l, r) | Natural(l, r) => (l, r),
        _ => return None,
    };
    let (ls, rs) = (l.schema(cat).ok()?, r.schema(cat).ok()?);
    let shared: BTreeSet<String> = ls
        .iter()
        .filter(|c| rs.iter().any(|d| d.0 == c.0))
        .map(|c| c.0.clone())
        .collect();
    let keep = |s: &Schema| -> Vec<String> {
        s.iter()
            .filter(|c| want.contains(&c.0) || shared.contains(&c.0))
            .map(|c| c.0.clone())
            .collect()
    };
    let (kl, kr) = (keep(&ls), keep(&rs));
    if kl.len() == ls.len() && kr.len() == rs.len() {
        return None; // nothing to prune: do not fire (prevents infinite rewriting)
    }
    let narrowed = |keep: Vec<String>, s: &Schema, side: &Plan| {
        if keep.len() == s.len() {
            side.clone()
        } else {
            Project(keep, b(side.clone()))
        }
    };
    let (nl, nr) = (narrowed(kl, &ls, l), narrowed(kr, &rs, r));
    let joined = if matches!(&**inner, Cross(..)) {
        Cross(b(nl), b(nr))
    } else {
        Natural(b(nl), b(nr))
    };
    Some(Project(want.clone(), b(joined)))
}
pub(crate) fn rule_select_through_agg(p: &Plan, _: &Catalog) -> Option<Plan> {
    let Select(e, inner) = p else { return None };
    let Aggregate { group, aggs, input } = &**inner else {
        return None;
    };
    e.col_set()
        .iter()
        .all(|c| group.contains(c))
        .then(|| Aggregate {
            group: group.clone(),
            aggs: aggs.clone(),
            input: b(select(e.clone(), (**input).clone())),
        })
}

/// Apply rules bottom-up until nothing fires (capped: a buggy rule set that cycles would otherwise hang).
pub(crate) fn optimize(plan: &Plan, cat: &Catalog, rules: &[Rule]) -> Plan {
    fn go(p: &Plan, cat: &Catalog, rules: &[Rule], fuel: &mut u32) -> Plan {
        let p = p.map_children(&mut |c| go(c, cat, rules, fuel));
        for rule in rules {
            if *fuel == 0 {
                return p;
            }
            if let Some(q) = rule(&p, cat) {
                *fuel -= 1;
                return go(&q, cat, rules, fuel); // the new node's children may enable further rules
            }
        }
        p
    }
    let mut fuel = 200;
    go(plan, cat, rules, &mut fuel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expr::{bin, col, int};
    use crate::plan::{cross, project, scan};
    use crate::relation::Type;

    fn cat() -> Catalog {
        let s = |a: &str, b: &str| vec![(a.to_string(), Type::Int), (b.to_string(), Type::Int)];
        Catalog::from([
            ("R".to_string(), s("a", "b")),
            ("U".to_string(), s("x", "y")),
        ])
    }

    #[test]
    fn pushdown_routes_each_conjunct_to_its_side_and_keeps_the_rest_on_top() {
        let p = select(
            and(
                and(bin(Op::Lt, col("a"), int(3)), bin(Op::Eq, col("y"), int(1))),
                bin(Op::Eq, col("a"), col("x")),
            ),
            cross(scan("R"), scan("U")),
        );
        let out = rule_push_select(&p, &cat()).unwrap();
        assert_eq!(
            out.tree(),
            "σ[a = x]\n  └ ×\n    └ σ[a < 3]\n      └ R\n    └ σ[y = 1]\n      └ U\n"
        );
    }

    #[test]
    fn projection_pushdown_does_not_fire_when_nothing_can_be_pruned() {
        assert!(
            rule_push_project(
                &project(&["a", "b", "x", "y"], cross(scan("R"), scan("U"))),
                &cat()
            )
            .is_none()
        );
        assert!(rule_push_project(&project(&["a"], cross(scan("R"), scan("U"))), &cat()).is_some());
    }

    #[test]
    fn a_cycling_rule_set_stops_when_the_fuel_runs_out() {
        // Commutation always fires, so without fuel this would rewrite forever.
        let out = optimize(&cross(scan("R"), scan("U")), &cat(), &[rule_join_commute]);
        assert!(matches!(out, Cross(..)));
    }
}

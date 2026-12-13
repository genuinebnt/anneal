//! The brute-force oracle: enumerate every variable assignment over the active domain, stratum by stratum, until
//! nothing changes. Slow and obviously right.

use std::collections::{BTreeMap, BTreeSet};

use crate::eval::aggregate;
use crate::program::{Lit, Program, Term};

pub(crate) fn oracle(prog: &Program, order: &[String]) -> BTreeMap<String, BTreeSet<Vec<i64>>> {
    let mut rels: BTreeMap<String, BTreeSet<Vec<i64>>> = BTreeMap::new();
    let mut domain: BTreeSet<i64> = BTreeSet::new();
    for (p, t) in &prog.facts {
        rels.entry(p.clone()).or_default().insert(t.clone());
        domain.extend(t);
    }
    for r in &prog.rules {
        rels.entry(r.head.pred.clone()).or_default();
        let mut consts: Vec<Term> = r.head.args.clone();
        for l in &r.body {
            match l {
                Lit::Pos(a) | Lit::Neg(a) => consts.extend(&a.args),
                Lit::Neq(x, y) => consts.extend([*x, *y]),
            }
        }
        domain.extend(consts.iter().filter_map(|t| {
            if let Term::Const(c) = t {
                Some(*c)
            } else {
                None
            }
        }));
    }
    let dom: Vec<i64> = domain.into_iter().collect();
    let ev = |t: &Term, a: &[i64]| match t {
        Term::Const(c) => *c,
        Term::Var(v) => a[*v],
    };
    for pred in order {
        loop {
            let mut changed = false;
            for r in prog.rules.iter().filter(|r| &r.head.pred == pred) {
                let mut rows = vec![];
                let mut a = vec![0usize; r.nvars];
                'assign: loop {
                    let vals: Vec<i64> = a.iter().map(|&i| dom[i]).collect();
                    let ok = r.body.iter().all(|l| match l {
                        Lit::Pos(at) => rels.get(&at.pred).is_some_and(|s| {
                            s.contains(&at.args.iter().map(|t| ev(t, &vals)).collect::<Vec<_>>())
                        }),
                        Lit::Neg(at) => !rels.get(&at.pred).is_some_and(|s| {
                            s.contains(&at.args.iter().map(|t| ev(t, &vals)).collect::<Vec<_>>())
                        }),
                        Lit::Neq(x, y) => ev(x, &vals) != ev(y, &vals),
                    });
                    if ok {
                        rows.push(r.head.args.iter().map(|t| ev(t, &vals)).collect::<Vec<_>>());
                    }
                    let mut k = 0;
                    loop {
                        if k == a.len() {
                            break 'assign;
                        }
                        a[k] += 1;
                        if a[k] < dom.len() {
                            break;
                        }
                        a[k] = 0;
                        k += 1;
                    }
                }
                let rows = if r.agg.is_some() {
                    aggregate(r, rows)
                } else {
                    rows
                };
                for t in rows {
                    changed |= rels.get_mut(pred).unwrap().insert(t);
                }
            }
            if !changed {
                break;
            }
        }
    }
    rels
}

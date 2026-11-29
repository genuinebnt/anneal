//! Stage 7: magic sets (lite). Adorn the program for a goal's binding pattern, guard every rule with a magic atom and
//! pass bindings sideways, so bottom-up evaluation derives only facts relevant to the goal. Positive programs only.

use std::collections::{HashMap, HashSet};

use crate::parser::vars_of;
use crate::program::{Atom, Lit, Program, Rule, Term};

fn adornment(args: &[Term], bound: &HashSet<usize>) -> String {
    args.iter()
        .map(|t| {
            if matches!(t, Term::Const(_)) || matches!(t, Term::Var(v) if bound.contains(v)) {
                'b'
            } else {
                'f'
            }
        })
        .collect()
}
fn pick(args: &[Term], ad: &str) -> Vec<Term> {
    args.iter()
        .zip(ad.chars())
        .filter(|(_, c)| *c == 'b')
        .map(|(t, _)| *t)
        .collect()
}
pub(crate) fn magic_rewrite(p: &Program) -> Result<(Program, String, String), String> {
    let q = p.query.clone().ok_or("no query")?;
    let idb: HashSet<String> = p.rules.iter().map(|r| r.head.pred.clone()).collect();
    if !idb.contains(&q.pred) {
        return Err("query predicate is extensional".into());
    }
    let mut rules_for: HashMap<String, Vec<Rule>> = HashMap::new();
    for r in &p.rules {
        rules_for
            .entry(r.head.pred.clone())
            .or_default()
            .push(r.clone());
    }
    for (pred, t) in &p.facts {
        if idb.contains(pred) {
            let head = Atom {
                pred: pred.clone(),
                args: t.iter().map(|&c| Term::Const(c)).collect(),
            };
            rules_for.get_mut(pred).unwrap().push(Rule {
                head,
                agg: None,
                body: vec![],
                nvars: 0,
            });
        }
    }
    let q_ad = adornment(&q.args, &HashSet::new());
    let mut out_rules = vec![];
    let mut todo = vec![(q.pred.clone(), q_ad.clone())];
    let mut seen: HashSet<(String, String)> = todo.iter().cloned().collect();
    while let Some((pr, ad)) = todo.pop() {
        for r in &rules_for[&pr] {
            if r.agg.is_some() || r.body.iter().any(|l| matches!(l, Lit::Neg(_))) {
                return Err("magic sets (lite) only handles positive programs".into());
            }
            let mut bound: HashSet<usize> = vars_of(&pick(&r.head.args, &ad)).collect();
            let magic_p = Atom {
                pred: format!("m_{pr}__{ad}"),
                args: pick(&r.head.args, &ad),
            };
            let mut body = vec![Lit::Pos(magic_p)];
            for l in &r.body {
                match l {
                    Lit::Pos(a) if idb.contains(&a.pred) => {
                        let beta = adornment(&a.args, &bound);
                        out_rules.push(Rule {
                            head: Atom {
                                pred: format!("m_{}__{beta}", a.pred),
                                args: pick(&a.args, &beta),
                            },
                            agg: None,
                            body: body.clone(), // sideways information passing: everything to the left
                            nvars: r.nvars,
                        });
                        body.push(Lit::Pos(Atom {
                            pred: format!("{}__{beta}", a.pred),
                            args: a.args.clone(),
                        }));
                        if seen.insert((a.pred.clone(), beta.clone())) {
                            todo.push((a.pred.clone(), beta));
                        }
                        bound.extend(vars_of(&a.args));
                    }
                    Lit::Pos(a) => {
                        body.push(l.clone());
                        bound.extend(vars_of(&a.args));
                    }
                    _ => body.push(l.clone()),
                }
            }
            out_rules.push(Rule {
                head: Atom {
                    pred: format!("{pr}__{ad}"),
                    args: r.head.args.clone(),
                },
                agg: None,
                body,
                nvars: r.nvars,
            });
        }
    }
    let mut facts: Vec<_> = p
        .facts
        .iter()
        .filter(|(pr, _)| !idb.contains(pr))
        .cloned()
        .collect();
    let seed: Vec<i64> = pick(&q.args, &q_ad)
        .iter()
        .map(|t| {
            if let Term::Const(c) = t {
                *c
            } else {
                unreachable!()
            }
        })
        .collect();
    facts.push((format!("m_{}__{q_ad}", q.pred), seed));
    let prog = Program {
        rules: out_rules,
        facts,
        query: None,
        names: p.names.clone(),
    };
    Ok((prog, format!("{}__{q_ad}", q.pred), q_ad))
}
pub(crate) fn matches_goal(t: &[i64], q: &Atom) -> bool {
    q.args
        .iter()
        .zip(t)
        .all(|(a, v)| !matches!(a, Term::Const(c) if c != v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;

    #[test]
    fn constants_and_bound_variables_adorn_as_b() {
        let args = [Term::Const(1), Term::Var(0), Term::Var(1)];
        assert_eq!(adornment(&args, &HashSet::from([1])), "bfb");
    }

    #[test]
    fn the_rewrite_names_the_adorned_goal_and_refuses_negation() {
        let p = parse("e(1,2). t(X,Y) :- e(X,Y). t(X,Z) :- t(X,Y), e(Y,Z). ?- t(1,X).").unwrap();
        let (_, adorned, ad) = magic_rewrite(&p).unwrap();
        assert_eq!((adorned.as_str(), ad.as_str()), ("t__bf", "bf"));
        let neg = parse("e(1). f(2). t(X) :- e(X), not f(X). ?- t(1).").unwrap();
        assert!(magic_rewrite(&neg).is_err());
        assert!(matches_goal(&[1, 9], &p.query.unwrap()));
    }
}

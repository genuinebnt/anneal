//! Section 5: DATALOG, evaluated bottom-up, naive and semi-naive. Semi-naive joins each rule only against the facts
//! that are new since the last round, so it does far less work. Both compute the whole least model and always
//! terminate, even on cyclic graphs where top-down SLD loops.

use std::collections::{BTreeSet, HashMap};

use crate::parser::{Clause, parse_program};
use crate::terms::T::{F, V};
use crate::terms::{T, show};

pub(crate) type Rel = BTreeSet<Vec<String>>;
pub(crate) struct Datalog {
    rules: Vec<Clause>,
    facts: HashMap<String, Rel>,
}
fn dl_key(t: &T) -> String {
    let F(f, a) = t else {
        panic!("datalog atom expected")
    };
    format!("{f}/{}", a.len())
}
fn dl_args(t: &T) -> &[T] {
    let F(_, a) = t else { panic!() };
    a
}
impl Datalog {
    pub(crate) fn parse(src: &str) -> Datalog {
        let mut d = Datalog {
            rules: vec![],
            facts: HashMap::new(),
        };
        for (c, _) in parse_program(src) {
            if c.body.is_empty() {
                let tuple: Vec<String> = dl_args(&c.head).iter().map(show).collect();
                d.facts.entry(dl_key(&c.head)).or_default().insert(tuple);
            } else {
                d.rules.push(c);
            }
        }
        d
    }
}
/// Join the body atoms left to right; atom `delta_at` (if any) reads from `delta`, the others from `full`.
// A recursive join carries its whole state down; bundling it into a struct would hide which part each level changes.
#[allow(clippy::too_many_arguments)]
fn dl_join(
    body: &[T],
    i: usize,
    bind: &mut HashMap<usize, String>,
    full: &HashMap<String, Rel>,
    delta: &HashMap<String, Rel>,
    delta_at: Option<usize>,
    work: &mut u64,
    emit: &mut dyn FnMut(&HashMap<usize, String>),
) {
    if i == body.len() {
        emit(bind);
        return;
    }
    let src = if delta_at == Some(i) { delta } else { full };
    let Some(rel) = src.get(&dl_key(&body[i])) else {
        return;
    };
    for tuple in rel {
        *work += 1;
        let mut added = vec![];
        let mut ok = true;
        for (a, c) in dl_args(&body[i]).iter().zip(tuple) {
            match a {
                V(v) => match bind.get(v) {
                    Some(b) if b != c => {
                        ok = false;
                        break;
                    }
                    Some(_) => {}
                    None => {
                        bind.insert(*v, c.clone());
                        added.push(*v);
                    }
                },
                other => {
                    if show(other) != *c {
                        ok = false;
                        break;
                    }
                }
            }
        }
        if ok {
            dl_join(body, i + 1, bind, full, delta, delta_at, work, emit);
        }
        for v in added {
            bind.remove(&v);
        }
    }
}
fn dl_head(head: &T, bind: &HashMap<usize, String>) -> Vec<String> {
    dl_args(head)
        .iter()
        .map(|a| {
            if let V(v) = a {
                bind[v].clone()
            } else {
                show(a)
            }
        })
        .collect()
}
/// Returns (relations, iterations, join work).
pub(crate) fn dl_eval(d: &Datalog, semi_naive: bool) -> (HashMap<String, Rel>, usize, u64) {
    let mut full = d.facts.clone();
    let mut delta = d.facts.clone();
    let (mut iters, mut work) = (0, 0u64);
    loop {
        iters += 1;
        let mut derived: HashMap<String, Rel> = HashMap::new();
        for r in &d.rules {
            let positions: Vec<Option<usize>> = if semi_naive {
                (0..r.body.len()).map(Some).collect()
            } else {
                vec![None]
            };
            for pos in positions {
                let mut emit = |b: &HashMap<usize, String>| {
                    derived
                        .entry(dl_key(&r.head))
                        .or_default()
                        .insert(dl_head(&r.head, b));
                };
                dl_join(
                    &r.body,
                    0,
                    &mut HashMap::new(),
                    &full,
                    &delta,
                    pos,
                    &mut work,
                    &mut emit,
                );
            }
        }
        let mut new_delta: HashMap<String, Rel> = HashMap::new();
        for (k, rel) in derived {
            for t in rel {
                if full.entry(k.clone()).or_default().insert(t.clone()) {
                    new_delta.entry(k.clone()).or_default().insert(t);
                }
            }
        }
        if new_delta.is_empty() {
            return (full, iters, work);
        }
        delta = new_delta;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semi_naive_derives_the_same_model_with_no_more_work() {
        let d = Datalog::parse(
            "edge(a,b).\nedge(b,c).\nedge(c,a).\npath(X,Y) :- edge(X,Y).\npath(X,Y) :- path(X,Z), edge(Z,Y).\n",
        );
        let (naive, _, naive_work) = dl_eval(&d, false);
        let (semi, _, semi_work) = dl_eval(&d, true);
        assert_eq!(
            naive["path/2"].len(),
            9,
            "on a 3-cycle every node reaches every node"
        );
        assert_eq!(naive["path/2"], semi["path/2"]);
        assert!(semi_work <= naive_work);
    }
}

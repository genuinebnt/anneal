//! Test-case reduction: delta debugging (ddmin) over the rows, then predicate shrinking, repeated to a fixed point.
//! The failing oracle is the only thing the reducer needs.

use crate::corpus::SCHEMA;
use crate::engine::Db;
use crate::sql::{Expr, Join, Select};

/// ddmin over a list: try deleting chunks, halving the chunk size until single elements cannot be removed.
fn ddmin<T: Clone>(mut items: Vec<T>, still_fails: &mut dyn FnMut(&[T]) -> bool) -> Vec<T> {
    let mut chunk = items.len().max(1);
    loop {
        let (mut start, mut removed) = (0, false);
        while start < items.len() {
            let mut candidate = items.clone();
            candidate.drain(start..(start + chunk).min(items.len()));
            if still_fails(&candidate) {
                items = candidate;
                removed = true;
            } else {
                start += chunk;
            }
        }
        if chunk > 1 {
            chunk /= 2;
        } else if !removed {
            return items; // 1-minimal: removing any single element loses the failure
        }
    }
}
/// Every expression obtained by one local simplification, anywhere in the tree. All are strictly simpler.
fn shrinks(e: &Expr) -> Vec<Expr> {
    let mut out = vec![];
    match e {
        Expr::Col(_) => out.push(Expr::Lit(None)),
        Expr::Lit(_) => {}
        Expr::Bin(o, a, b) => {
            out.extend([(**a).clone(), (**b).clone()]);
            out.extend(
                shrinks(a)
                    .into_iter()
                    .map(|a| Expr::Bin(*o, Box::new(a), b.clone())),
            );
            out.extend(
                shrinks(b)
                    .into_iter()
                    .map(|b| Expr::Bin(*o, a.clone(), Box::new(b))),
            );
        }
        Expr::Not(a) => {
            out.push((**a).clone());
            out.extend(shrinks(a).into_iter().map(|a| Expr::Not(Box::new(a))));
        }
        Expr::IsNull(a) => {
            out.push((**a).clone());
            out.extend(shrinks(a).into_iter().map(|a| Expr::IsNull(Box::new(a))));
        }
    }
    out
}
pub(crate) fn reduce(
    mut db: Db,
    mut q: Select,
    failing: &dyn Fn(&Db, &Select) -> bool,
) -> (Db, Select) {
    assert!(failing(&db, &q), "reducer needs a failing input");
    loop {
        let before = (rows_in(&db), q.clone());
        for (name, _) in SCHEMA {
            let base = db.clone(); // a private snapshot: each candidate is judged against the same state
            let kept = ddmin(db.tables[name].rows.clone(), &mut |rows| {
                let mut c = base.clone();
                c.tables.get_mut(name).unwrap().rows = rows.to_vec();
                failing(&c, &q)
            });
            db.tables.get_mut(name).unwrap().rows = kept;
        }
        // Greedy predicate shrinking: take the first simpler filter / ON clause that still fails.
        while let Some(better) = q.filter.as_ref().and_then(|f| {
            shrinks(f)
                .into_iter()
                .map(|f| Select {
                    filter: Some(f),
                    ..q.clone()
                })
                .find(|c| failing(&db, c))
        }) {
            q = better;
        }
        while let Some(better) = q.join.as_ref().and_then(|j| {
            shrinks(&j.on)
                .into_iter()
                .map(|on| Select {
                    join: Some(Join { on, ..j.clone() }),
                    ..q.clone()
                })
                .find(|c| failing(&db, c))
        }) {
            q = better;
        }
        if (rows_in(&db), q.clone()) == before {
            return (db, q);
        }
    }
}
pub(crate) fn rows_in(db: &Db) -> usize {
    db.tables.values().map(|t| t.rows.len()).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ddmin_finds_the_two_culprits_and_nothing_else() {
        let items: Vec<u32> = (0..40).collect();
        let got = ddmin(items, &mut |xs: &[u32]| xs.contains(&7) && xs.contains(&31));
        assert_eq!(got, [7, 31]);
    }

    #[test]
    fn every_shrink_is_simpler_and_none_grows() {
        let e = Expr::Not(Box::new(Expr::IsNull(Box::new(Expr::Col("t.a".into())))));
        let s = shrinks(&e);
        assert!(!s.is_empty());
        // a column becomes NULL (same size, but no data left); every other step drops a node
        assert!(s.iter().all(|x| x.size() <= e.size() && *x != e));
        assert!(
            s.contains(&Expr::IsNull(Box::new(Expr::Col("t.a".into())))),
            "a node can be replaced by its child"
        );
    }
}

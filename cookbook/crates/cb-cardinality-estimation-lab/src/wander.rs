//! Estimator 3: wander join. Pick a random row of the filtered root, follow the indexes to a random matching row of each
//! neighbour, and multiply the fanouts seen. Each walk is an unbiased (Horvitz-Thompson) estimate.

use crate::Rng;
use crate::query::{Query, incident, passes};
use crate::schema::{Db, EDGES};
use crate::stats::Stats;

/// One random walk from `row` of table `t` through its subtree; returns the Horvitz-Thompson weight (0 when the walk dies).
fn walk(
    db: &Db,
    s: &Stats,
    q: &Query,
    t: usize,
    row: usize,
    from: Option<usize>,
    r: &mut Rng,
) -> f64 {
    let mut w = 1.0;
    for (e, mine, o, _) in incident(q, t, from) {
        let next = if EDGES[e].2 == t {
            // I am the parent: any of the children whose fk equals my key; fanout = number of candidates.
            let cands = &s.children[e][db.t[t][EDGES[e].3][row] as usize];
            if cands.is_empty() {
                return 0.0;
            }
            w *= cands.len() as f64;
            cands[r.below(cands.len() as u64) as usize] as usize
        } else {
            db.t[t][mine][row] as usize // I am the child: the parent is the single row addressed by the fk
        };
        if !passes(db, q, o, next) {
            return 0.0;
        }
        w *= walk(db, s, q, o, next, Some(t), r);
        if w == 0.0 {
            return 0.0;
        }
    }
    w
}

pub(crate) fn est_wander(db: &Db, s: &Stats, q: &Query, walks: usize, r: &mut Rng) -> f64 {
    // Root = the table with the smallest estimated filtered size; its filtered rows are enumerated once (a cheap scan).
    let root = *q
        .tables()
        .iter()
        .min_by(|&&a, &&b| s.base(q, a).partial_cmp(&s.base(q, b)).unwrap())
        .unwrap();
    let rows: Vec<usize> = (0..db.rows(root))
        .filter(|&i| passes(db, q, root, i))
        .collect();
    if rows.is_empty() {
        return 0.0;
    }
    let total: f64 = (0..walks)
        .map(|_| {
            walk(
                db,
                s,
                q,
                root,
                rows[r.below(rows.len() as u64) as usize],
                None,
                r,
            )
        })
        .sum();
    rows.len() as f64 * total / walks as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::true_card;
    use crate::schema::{CAST, PERSON, TITLE, gen_db};
    use crate::stats::build_stats;

    #[test]
    fn many_walks_average_to_the_true_size() {
        let db = gen_db(4);
        let s = build_stats(&db);
        let q = Query {
            mask: 1 << CAST | 1 << TITLE | 1 << PERSON,
            preds: vec![],
        };
        let est = est_wander(&db, &s, &q, 50_000, &mut Rng(9));
        let truth = true_card(&db, &q);
        assert!((est / truth - 1.0).abs() < 0.1, "est {est}, truth {truth}");
    }

    #[test]
    fn a_filter_that_passes_nothing_gives_zero() {
        let db = gen_db(4);
        let s = build_stats(&db);
        let q = Query {
            mask: 1 << TITLE,
            preds: vec![crate::query::Pred {
                t: TITLE,
                c: 2,
                lo: 0,
                hi: 0,
            }],
        };
        assert_eq!(est_wander(&db, &s, &q, 100, &mut Rng(9)), 0.0);
    }
}

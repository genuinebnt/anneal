//! The random workload: connected sets of 1 to 5 tables, filters on values taken from real rows, and the correlated
//! predicate pairs where multiplying selectivities is wrong.

use crate::Rng;
use crate::query::{Pred, Query};
use crate::schema::{CAST, Db, FCOLS, NT, PERSON, TITLE, neighbours};

/// A random connected set of `k` tables, by growing from a random seed table along join edges.
fn random_mask(r: &mut Rng, k: usize) -> u32 {
    let mut mask = 1u32 << r.below(NT as u64);
    while (mask.count_ones() as usize) < k {
        let nb = neighbours(mask);
        mask |= 1 << nb[r.below(nb.len() as u64) as usize];
    }
    mask
}

fn random_pred(db: &Db, r: &mut Rng, t: usize, c: usize) -> Pred {
    let v = db.t[t][c][r.below(db.rows(t) as u64) as usize]; // value taken from a real row: filters hit existing data
    let width = if (t, c) == (TITLE, 2) || (t, c) == (PERSON, 2) {
        r.below(20) as i64
    } else {
        0
    };
    Pred {
        t,
        c,
        lo: v - width,
        hi: v + width,
    }
}

pub(crate) fn random_query(db: &Db, r: &mut Rng, k: usize) -> Query {
    let mask = random_mask(r, k);
    let mut preds: Vec<Pred> = vec![];
    for t in (0..NT).filter(|&t| mask >> t & 1 == 1) {
        let cols: Vec<usize> = FCOLS.iter().filter(|f| f.0 == t).map(|f| f.1).collect();
        if !cols.is_empty() && r.chance(0.5) {
            let c = cols[r.below(cols.len() as u64) as usize];
            preds.push(random_pred(db, r, t, c));
        }
    }
    // Correlated predicate pairs: the situations where multiplying selectivities is wrong.
    if mask & 1 == 1 && r.chance(0.4) {
        let k = r.below(7) as i64;
        preds.retain(|p| !(p.t == TITLE && (p.c == 1 || p.c == 3)));
        preds.push(Pred {
            t: TITLE,
            c: 1,
            lo: k,
            hi: k,
        });
        preds.push(Pred {
            t: TITLE,
            c: 3,
            lo: k * 3 % 20,
            hi: k * 3 % 20,
        });
    }
    if mask >> PERSON & 1 == 1 && mask >> CAST & 1 == 1 && r.chance(0.4) {
        let g = r.below(2) as i64;
        preds.retain(|p| !((p.t == PERSON && p.c == 1) || (p.t == CAST && p.c == 2)));
        preds.push(Pred {
            t: PERSON,
            c: 1,
            lo: g,
            hi: g,
        });
        preds.push(Pred {
            t: CAST,
            c: 2,
            lo: g * 6,
            hi: g * 6 + 5,
        });
    }
    Query { mask, preds }
}

pub(crate) fn correlated(q: &Query) -> bool {
    (q.pred(TITLE, 1).is_some() && q.pred(TITLE, 3).is_some())
        || (q.pred(PERSON, 1).is_some() && q.pred(CAST, 2).is_some())
}

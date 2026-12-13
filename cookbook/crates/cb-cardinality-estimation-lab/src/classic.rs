//! Estimators 1 and 2. Independence: filtered base sizes multiplied, divided by max(ndv) per join. Histogram join:
//! per edge, intersect aligned key buckets of the filtered inputs.

use crate::query::{Query, passes};
use crate::schema::{Db, EDGES};
use crate::stats::{BKT, Stats};

pub(crate) fn est_independence(s: &Stats, q: &Query) -> f64 {
    let base: f64 = q.tables().iter().map(|&t| s.base(q, t)).product();
    q.edges().iter().fold(base, |acc, &e| acc / s.edge_ndv[e])
}

/// Aligned-bucket join per edge on the FILTERED inputs: bucket the join key into BKT equi-width buckets on both sides (count and ndv
/// per bucket), then size = sum over buckets of c1 * c2 / max(ndv1, ndv2). Captures key skew AND predicate/key correlation per edge.
pub(crate) fn est_histjoin(db: &Db, s: &Stats, q: &Query) -> f64 {
    let mut est: f64 = q.tables().iter().map(|&t| s.base(q, t)).product();
    for e in q.edges() {
        let (ct, cc, pt, pc) = EDGES[e];
        let side = |t: usize, c: usize| {
            let (mut cnt, mut seen) = (vec![0.0; BKT], vec![std::collections::HashSet::new(); BKT]);
            let mut n = 0.0;
            for r in (0..db.rows(t)).filter(|&r| passes(db, q, t, r)) {
                let k = db.t[t][c][r];
                let b = (k * BKT as i64 / db.rows(pt) as i64) as usize;
                cnt[b] += 1.0;
                seen[b].insert(k);
                n += 1.0;
            }
            (
                cnt,
                seen.iter().map(|x| x.len() as f64).collect::<Vec<f64>>(),
                n,
            )
        };
        let ((ca, na, n1), (cb, nb, n2)) = (side(ct, cc), side(pt, pc));
        if n1 == 0.0 || n2 == 0.0 {
            return 0.0;
        }
        let size: f64 = (0..BKT)
            .filter(|&b| na[b].max(nb[b]) > 0.0)
            .map(|b| ca[b] * cb[b] / na[b].max(nb[b]))
            .sum();
        est *= size / (n1 * n2);
    }
    est
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::Pred;
    use crate::schema::{CAST, TITLE, gen_db};
    use crate::stats::build_stats;

    #[test]
    fn independence_is_exact_without_filters_on_a_pk_join() {
        // max(ndv) is ndv(pk) = rows(title), so rows(cast) * rows(title) / max(ndv) is exactly rows(cast).
        let db = gen_db(3);
        let s = build_stats(&db);
        let q = Query {
            mask: 1 << CAST | 1 << TITLE,
            preds: vec![],
        };
        let est = est_independence(&s, &q);
        assert!(
            (est - db.rows(CAST) as f64).abs() / (db.rows(CAST) as f64) < 0.05,
            "{est}"
        );
    }

    #[test]
    fn histogram_join_sees_a_filter_on_the_join_key_side() {
        let db = gen_db(3);
        let s = build_stats(&db);
        // Only blockbusters (low ids): their cast rows are far more than rows(title) * fraction suggests.
        let q = Query {
            mask: 1 << CAST | 1 << TITLE,
            preds: vec![Pred {
                t: TITLE,
                c: 0,
                lo: 0,
                hi: 49,
            }],
        };
        let truth = crate::query::true_card(&db, &q);
        let (ind, hist) = (est_independence(&s, &q), est_histjoin(&db, &s, &q));
        assert!(
            (hist - truth).abs() < (ind - truth).abs(),
            "truth {truth}, independence {ind}, histogram {hist}"
        );
    }
}

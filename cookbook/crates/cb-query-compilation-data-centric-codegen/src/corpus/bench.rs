//! The two fixed benchmark queries (a filter with GROUP BY, and a hash join with GROUP BY), their database, and the
//! hand-written native loop that is the baseline for the first.

use crate::corpus::random::{Rng, gen_table, join};
use crate::plan::{Agg, AggFn, BinOp, Db, Expr, Plan, Query, V, bin};

pub(crate) fn bench_db(rows: usize) -> Db {
    let mut rng = Rng::new(99);
    vec![
        gen_table(&mut rng, rows, &[1000, 1000, 100, 16], 20),
        gen_table(&mut rng, 800, &[1000, 50, 8], 0),
    ]
}
/// SELECT c3, COUNT(*), SUM(c1*c2 + 3), MAX(c1) FROM t0 WHERE c1 < 900 AND c2 > 20 AND c0 % 7 <> 0 GROUP BY c3
pub(crate) fn filter_query(rows: usize) -> (Db, Query) {
    use BinOp::*;
    let (c, k) = (Expr::Col, |x| Expr::Lit(Some(x)));
    let pred = bin(
        And,
        bin(
            And,
            bin(Ne, bin(Mod, c(0), k(7)), k(0)),
            bin(Lt, c(1), bin(Mul, k(30), k(30))),
        ),
        bin(Gt, c(2), k(20)),
    );
    let agg = Agg {
        group: vec![3],
        aggs: vec![
            (AggFn::CountStar, k(0)),
            (AggFn::Sum, bin(Add, bin(Mul, c(1), c(2)), k(3))),
            (AggFn::Max, c(1)),
        ],
    };
    (
        bench_db(rows),
        Query {
            plan: Plan::Filter(Box::new(Plan::Scan(0)), pred),
            agg: Some(agg),
        },
    )
}
/// SELECT d.c2, COUNT(*), SUM(t.c1 + d.c1) FROM t0 t JOIN t1 d ON d.c0 = t.c0 WHERE t.c2 < 60 AND d.c1 < 40 GROUP BY d.c2
pub(crate) fn join_query(rows: usize) -> (Db, Query) {
    use BinOp::*;
    let (c, k) = (Expr::Col, |x| Expr::Lit(Some(x)));
    let probe = Plan::Filter(Box::new(Plan::Scan(0)), bin(Lt, c(2), k(60)));
    let build = Plan::Filter(Box::new(Plan::Scan(1)), bin(Lt, c(1), k(40)));
    let agg = Agg {
        group: vec![6],
        aggs: vec![(AggFn::CountStar, k(0)), (AggFn::Sum, bin(Add, c(1), c(5)))],
    };
    (
        bench_db(rows),
        Query {
            plan: join(build, probe, 0, 0),
            agg: Some(agg),
        },
    )
}
/// What a native compiler would make of the generated code for `filter_query`, written by hand: the baseline.
pub(crate) fn hand_filter(db: &Db) -> Vec<Vec<V>> {
    let t = &db[0];
    let mut acc = [(0i64, None::<i64>, None::<i64>, false); 17]; // 16 groups + NULL
    for i in 0..t.rows {
        let (c0, c1, c2) = (t.cols[0][i], t.cols[1][i], t.cols[2][i]);
        let (Some(a), Some(b), Some(c)) = (c0, c1, c2) else {
            continue;
        }; // every conjunct rejects NULL
        if a % 7 == 0 || b >= 900 || c <= 20 {
            continue;
        }
        let g = &mut acc[t.cols[3][i].map_or(16, |x| x as usize)];
        g.0 += 1;
        g.1 = Some(g.1.unwrap_or(0) + b * c + 3);
        g.2 = Some(g.2.map_or(b, |m| m.max(b)));
        g.3 = true;
    }
    acc.iter()
        .enumerate()
        .filter(|(_, g)| g.3)
        .map(|(k, g)| vec![(k < 16).then_some(k as i64), Some(g.0), g.1, g.2])
        .collect()
}

//! A random database and a random query over it.
use dbtest_kit::Rng;
use query_optimizer::{BinOp, ColRef, Db, Expr, NULL, Query, Row, and2, bin, col, make_db, or2, spec};

pub const COLS: [&str; 3] = ["k", "fk", "v"];

/// Four tables `t0..t3` of `(k, fk, v)`. `fk` points into the previous table's `k` (with NULLs and dangling values), so joins
/// along `fk = k` have real matches; `v` is skewed small. Rows are kept, so the oracle can read them.
pub struct World {
    pub data: Vec<Vec<Row>>,
}

impl World {
    pub fn random(rng: &mut Rng, rows: usize) -> World {
        let data = (0..4)
            .map(|t| {
                let n = rows + rng.below(rows as u64 / 2 + 1) as usize;
                (0..n)
                    .map(|i| {
                        let k = i as i64;
                        let prev = if t == 0 { 5 } else { rows as u64 };
                        let fk = if rng.chance(8) { NULL } else { rng.below(prev + 3) as i64 }; // some values dangle
                        let v = if rng.chance(8) { NULL } else { rng.skewed(8) as i64 };
                        vec![k, fk, v]
                    })
                    .collect()
            })
            .collect();
        World { data }
    }

    /// The same data under a chosen physical design: which columns are indexed.
    pub fn db(&self, indexed: &[usize]) -> Db {
        make_db(self.data.iter().enumerate().map(|(t, rows)| spec(&format!("t{t}"), &COLS, indexed, rows.clone())).collect())
    }

    /// A random join query over a run of adjacent tables `lo..=hi` (a chain `t(i).fk = t(i-1).k`), with random filters.
    pub fn query(&self, rng: &mut Rng) -> Query {
        let n = 2 + rng.below(3) as usize; // 2 to 4 tables in a chain
        let lo = rng.below(5 - n as u64) as usize;
        let hi = lo + n - 1;
        let tables: Vec<usize> = (lo..=hi).collect();
        // join keys: mostly the foreign key, sometimes the nullable `v` on both sides, so NULL = NULL must NOT match
        let mut conj: Vec<Expr> = (lo + 1..=hi)
            .map(|t| if rng.chance(25) { bin(BinOp::Eq, col(t, 2), col(t - 1, 2)) } else { bin(BinOp::Eq, col(t, 1), col(t - 1, 0)) })
            .collect();
        for _ in 0..rng.below(4) {
            let t = *rng.pick(&tables);
            let c = rng.below(3) as usize;
            let lit = Expr::Lit(rng.below(6) as i64);
            conj.push(match rng.below(5) {
                0 => bin(*rng.pick(&[BinOp::Lt, BinOp::Le, BinOp::Gt, BinOp::Ge, BinOp::Ne]), col(t, c), lit),
                1 => bin(BinOp::Eq, col(t, c), lit),
                2 => Expr::In(Box::new(col(t, c)), vec![rng.below(6) as i64, rng.below(6) as i64]),
                3 => or2(bin(BinOp::Eq, col(t, 2), lit), bin(BinOp::Gt, col(t, 0), Expr::Lit(rng.below(40) as i64))),
                _ => bin(BinOp::Lt, bin(BinOp::Add, col(t, 2), Expr::Lit(1)), Expr::Lit(rng.below(8) as i64 + 1)), // arithmetic
            });
        }
        let pred = conj.into_iter().reduce(and2).unwrap_or(Expr::Lit(1));
        let out = tables.iter().flat_map(|&t| [ColRef { t, c: 0 }, ColRef { t, c: 2 }]).collect();
        Query { tables, pred, out }
    }
}

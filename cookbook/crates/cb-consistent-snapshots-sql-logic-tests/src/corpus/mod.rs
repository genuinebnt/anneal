//! Seeded randomness for the checks: the generator, and random databases and queries over a two-table schema.

use crate::engine::{Db, Table};
use crate::sql::{Expr, Join, Op, Select, Val};

mod script; // the hand-written sqllogictest script

pub(crate) use script::SCRIPT;

/// A xorshift64 generator: small, fast and the same on every machine.
pub(crate) struct Rng(u64);
impl Rng {
    /// A generator seeded with `seed` (which must not be 0).
    pub(crate) fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

pub(crate) const SCHEMA: [(&str, [&str; 2]); 2] = [("t", ["a", "b"]), ("u", ["a", "c"])];
fn gen_cell(r: &mut Rng) -> Val {
    if r.below(5) == 0 {
        None
    } else {
        Some(r.below(4) as i64)
    } // small domain: joins and equalities actually hit
}
pub(crate) fn gen_db(r: &mut Rng) -> Db {
    let mut db = Db::default();
    for (n, cols) in SCHEMA {
        let rows = (0..r.below(7))
            .map(|_| vec![gen_cell(r), gen_cell(r)])
            .collect();
        db.tables.insert(
            n.into(),
            Table {
                cols: cols.iter().map(|c| format!("{n}.{c}")).collect(),
                rows,
            },
        );
    }
    db
}
fn gen_col(r: &mut Rng, joined: bool) -> Expr {
    let (t, cols) = SCHEMA[if joined { r.below(2) } else { 0 }];
    Expr::Col(format!("{t}.{}", cols[r.below(2)]))
}
pub(crate) fn gen_scalar(r: &mut Rng, joined: bool) -> Expr {
    match r.below(8) {
        0 => Expr::Lit(None),
        1 | 2 => Expr::Lit(Some(r.below(4) as i64)),
        3 => Expr::Bin(
            Op::Add,
            Box::new(gen_col(r, joined)),
            Box::new(Expr::Lit(Some(1))),
        ),
        _ => gen_col(r, joined),
    }
}
pub(crate) fn gen_pred(r: &mut Rng, joined: bool, depth: usize) -> Expr {
    match if depth == 0 { r.below(2) } else { r.below(6) } {
        0 => Expr::Bin(
            [Op::Eq, Op::Ne, Op::Lt, Op::Le, Op::Gt, Op::Ge][r.below(6)],
            Box::new(gen_scalar(r, joined)),
            Box::new(gen_scalar(r, joined)),
        ),
        1 => Expr::IsNull(Box::new(gen_scalar(r, joined))),
        2 => Expr::Not(Box::new(gen_pred(r, joined, depth - 1))),
        3 => Expr::Bin(
            Op::Or,
            Box::new(gen_pred(r, joined, depth - 1)),
            Box::new(gen_pred(r, joined, depth - 1)),
        ),
        _ => Expr::Bin(
            Op::And,
            Box::new(gen_pred(r, joined, depth - 1)),
            Box::new(gen_pred(r, joined, depth - 1)),
        ),
    }
}
fn gen_on(r: &mut Rng) -> Expr {
    let col = |s: &str| Box::new(Expr::Col(s.into()));
    match r.below(5) {
        0 => gen_pred(r, true, 1),
        1 => Expr::Bin(Op::Eq, col("u.a"), col("t.a")),
        _ => Expr::Bin(Op::Eq, col("t.a"), col("u.a")),
    }
}
pub(crate) fn gen_query(r: &mut Rng) -> Select {
    let join = (r.below(4) > 0).then(|| Join {
        table: "u".into(),
        left_outer: r.below(2) == 0,
        on: gen_on(r),
    });
    let filter = Some(gen_pred(r, join.is_some(), 3));
    Select {
        items: None,
        from: "t".into(),
        join,
        filter,
    }
}

pub(crate) fn gen_db_nonempty(r: &mut Rng) -> Db {
    loop {
        let db = gen_db(r);
        if db.tables.values().all(|t| t.rows.len() >= 4) {
            return db;
        }
    }
}

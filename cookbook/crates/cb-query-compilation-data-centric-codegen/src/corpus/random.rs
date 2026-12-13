//! Seeded random tables, expressions and plans for the differential test. `gen_case(seed)` gives one database and
//! one query; the same seed always gives the same case.

use std::rc::Rc;

use crate::plan::{Agg, AggFn, BinOp, Db, Expr, FALSE, Plan, Query, TRUE, Table, bin, width};

pub(crate) struct Rng(u64);
impl Rng {
    pub(crate) fn new(seed: u64) -> Rng {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..4 {
            r.next();
        }
        r
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn pm(&mut self, p: u64) -> bool {
        self.below(1000) < p
    }
}

pub(crate) fn gen_table(rng: &mut Rng, rows: usize, domains: &[u64], null_pm: u64) -> Rc<Table> {
    let cols = domains
        .iter()
        .map(|&d| {
            (0..rows)
                .map(|_| {
                    if rng.pm(null_pm) {
                        None
                    } else {
                        Some(rng.below(d) as i64)
                    }
                })
                .collect()
        })
        .collect();
    Rc::new(Table { cols, rows })
}
fn gen_int(rng: &mut Rng, w: usize, depth: u32) -> Expr {
    if depth == 0 || rng.pm(450) {
        return match rng.below(10) {
            0 => Expr::Lit(None),
            1 => Expr::Lit(Some(0)),
            2 | 3 => Expr::Lit(Some(rng.below(30) as i64)),
            _ => Expr::Col(rng.below(w as u64) as usize),
        };
    }
    let op = [BinOp::Add, BinOp::Sub, BinOp::Mul, BinOp::Mod][rng.below(4) as usize];
    bin(op, gen_int(rng, w, depth - 1), gen_int(rng, w, depth - 1))
}
fn gen_bool(rng: &mut Rng, w: usize, depth: u32) -> Expr {
    if depth > 0 && rng.pm(450) {
        return match rng.below(5) {
            0 => Expr::Not(Box::new(gen_bool(rng, w, depth - 1))),
            1 | 2 => bin(
                BinOp::And,
                gen_bool(rng, w, depth - 1),
                gen_bool(rng, w, depth - 1),
            ),
            _ => bin(
                BinOp::Or,
                gen_bool(rng, w, depth - 1),
                gen_bool(rng, w, depth - 1),
            ),
        };
    }
    match rng.below(12) {
        0 => Expr::IsNull(Box::new(gen_int(rng, w, 1))),
        1 => Expr::Lit([TRUE, FALSE, None][rng.below(3) as usize]),
        2..=6 => {
            let op = [
                BinOp::Eq,
                BinOp::Ne,
                BinOp::Lt,
                BinOp::Le,
                BinOp::Gt,
                BinOp::Ge,
            ][rng.below(6) as usize];
            bin(
                op,
                Expr::Col(rng.below(w as u64) as usize),
                Expr::Lit(Some(rng.below(40) as i64)),
            )
        }
        _ => {
            let op = [
                BinOp::Eq,
                BinOp::Ne,
                BinOp::Lt,
                BinOp::Le,
                BinOp::Gt,
                BinOp::Ge,
            ][rng.below(6) as usize];
            bin(op, gen_int(rng, w, 2), gen_int(rng, w, 2))
        }
    }
}
fn maybe_filter(rng: &mut Rng, p: Plan, db: &Db, pm: u64) -> Plan {
    if !rng.pm(pm) {
        return p;
    }
    let w = width(&p, db);
    let mut e = gen_bool(rng, w, 2);
    for _ in 0..rng.below(3) {
        e = bin(BinOp::And, e, gen_bool(rng, w, 1));
    }
    Plan::Filter(Box::new(p), e)
}
fn maybe_project(rng: &mut Rng, p: Plan, db: &Db, pm: u64) -> Plan {
    if !rng.pm(pm) {
        return p;
    }
    let w = width(&p, db);
    // keep column 0 first so that a join above still has a key with matches
    let mut es = vec![Expr::Col(0)];
    for _ in 0..1 + rng.below(3) {
        es.push(gen_int(rng, w, 2));
    }
    Plan::Project(Box::new(p), es)
}
pub(crate) fn join(build: Plan, probe: Plan, build_key: usize, probe_key: usize) -> Plan {
    Plan::Join {
        build: Box::new(build),
        probe: Box::new(probe),
        build_key,
        probe_key,
    }
}
/// Table 0 is the fact table; 1 and 2 are small dimensions. Column 0 of every table is a join key.
pub(crate) fn gen_case(seed: u64) -> (Db, Query) {
    let mut rng = Rng::new(seed);
    let nulls = 20 + rng.below(150);
    let fact_rows = rng.below(300) as usize; // includes empty and tiny inputs
    let fact = gen_table(&mut rng, fact_rows, &[20, 40, 40, 10], nulls);
    let d1_rows = rng.below(40) as usize;
    let d1 = gen_table(&mut rng, d1_rows, &[20, 40, 40], nulls);
    let d2_rows = rng.below(30) as usize;
    let d2 = gen_table(&mut rng, d2_rows, &[20, 40], nulls);
    let db: Db = vec![fact, d1, d2];
    let r = &mut rng;
    let mut p = maybe_filter(r, Plan::Scan(0), &db, 650);
    p = maybe_project(r, p, &db, 200);
    if r.pm(550) {
        let mut build = maybe_filter(r, Plan::Scan(1), &db, 400);
        if r.pm(150) {
            // bushy: the build side is itself a join
            build = join(Plan::Scan(2), build, 0, 0);
        }
        build = maybe_project(r, build, &db, 200);
        p = join(build, p, 0, 0);
        p = maybe_filter(r, p, &db, 350);
    }
    if r.pm(250) {
        let build = maybe_filter(r, Plan::Scan(2), &db, 400);
        let probe_key = r.below(width(&p, &db) as u64) as usize;
        p = join(build, p, 0, probe_key);
    }
    p = maybe_project(r, p, &db, 300);
    let w = width(&p, &db);
    let agg = r.pm(600).then(|| {
        let group = (0..r.below(3))
            .map(|_| r.below(w as u64) as usize)
            .collect();
        let fns = [
            AggFn::CountStar,
            AggFn::Count,
            AggFn::Sum,
            AggFn::Min,
            AggFn::Max,
        ];
        let aggs = (0..1 + r.below(3))
            .map(|_| (fns[r.below(5) as usize], gen_int(r, w, 2)))
            .collect();
        Agg { group, aggs }
    });
    (db, Query { plan: p, agg })
}

//! The seeded rows, the six kinds of query, how each runs on a layout, and the plain `Vec<Row>` oracle it must match.

use crate::layout::{Layout, Pred};
use crate::meter::Meter;
use crate::row::{Row, Val};
use crate::{CATS, NCOLS, Rng};

pub(crate) fn gen_rows(n: usize) -> Vec<Row> {
    let mut rng = Rng(0x5107_0001);
    (0..n)
        .map(|_| Row {
            id: rng.next() >> 16,
            qty: rng.below(1000) as u32,
            price: rng.below(100_000) as i64 - 20_000,
            cat: CATS[rng.below(CATS.len())].to_string(),
            name: (0..6 + rng.below(20))
                .map(|_| (b'a' + rng.below(26) as u8) as char)
                .collect(),
        })
        .collect()
}

#[derive(Clone, Debug)]
pub(crate) enum Query {
    Point(usize),
    Project(Vec<usize>, Vec<usize>),
    Sum(usize),
    FilterSum(String),
    Wide(i64),
    NameEq(String),
}
pub(crate) const KINDS: [&str; 6] = [
    "point read (full tuple)",
    "project 10 rows x 2 cols",
    "sum(col) over table",
    "sum(price) where cat=X",
    "wide: all cols where qty>900",
    "name = X (string eq)",
];
impl Query {
    pub(crate) fn kind(&self) -> usize {
        match self {
            Query::Point(_) => 0,
            Query::Project(..) => 1,
            Query::Sum(_) => 2,
            Query::FilterSum(_) => 3,
            Query::Wide(_) => 4,
            Query::NameEq(_) => 5,
        }
    }
}

pub(crate) fn run(q: &Query, l: &dyn Layout, m: &mut Meter) -> Vec<Vec<Val>> {
    let all: Vec<usize> = (0..NCOLS).collect();
    match q {
        Query::Point(r) => l.project(&[*r], &all, m),
        Query::Project(rows, cols) => l.project(rows, cols, m),
        Query::Sum(c) => vec![vec![Val::I(l.sum_col(*c, m))]],
        Query::FilterSum(cat) => {
            // Late materialisation: filter on one column, fetch the other only for survivors.
            let ids = l.select(3, &Pred::EqStr(cat.clone()), m);
            let s: i64 = l.project(&ids, &[2], m).iter().map(|r| r[0].num()).sum();
            vec![vec![Val::I(s)]]
        }
        Query::Wide(t) => {
            let ids = l.select(1, &Pred::GtNum(*t), m);
            l.project(&ids, &all, m)
        }
        Query::NameEq(s) => l
            .select(4, &Pred::EqStr(s.clone()), m)
            .into_iter()
            .map(|r| vec![Val::U(r as u64)])
            .collect(),
    }
}

pub(crate) fn oracle(q: &Query, rows: &[Row]) -> Vec<Vec<Val>> {
    let all: Vec<Val> = Vec::new();
    let _ = all;
    let full = |r: &Row| (0..NCOLS).map(|c| r.val(c)).collect::<Vec<_>>();
    match q {
        Query::Point(r) => vec![full(&rows[*r])],
        Query::Project(rs, cs) => rs
            .iter()
            .map(|&r| cs.iter().map(|&c| rows[r].val(c)).collect())
            .collect(),
        Query::Sum(c) => vec![vec![Val::I(
            rows.iter()
                .fold(0i64, |a, r| a.wrapping_add(r.val(*c).num())),
        )]],
        Query::FilterSum(cat) => vec![vec![Val::I(
            rows.iter().filter(|r| r.cat == *cat).map(|r| r.price).sum(),
        )]],
        Query::Wide(t) => rows
            .iter()
            .filter(|r| r.qty as i64 > *t)
            .map(full)
            .collect(),
        Query::NameEq(s) => rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.name == *s)
            .map(|(i, _)| vec![Val::U(i as u64)])
            .collect(),
    }
}

pub(crate) fn gen_queries(rows: &[Row], n: usize) -> Vec<Query> {
    let mut rng = Rng(0xabc);
    (0..n)
        .map(|i| match i % 6 {
            0 => Query::Point(rng.below(rows.len())),
            1 => {
                let mut rs: Vec<usize> = (0..10).map(|_| rng.below(rows.len())).collect();
                rs.sort();
                Query::Project(rs, vec![rng.below(NCOLS), rng.below(NCOLS)])
            }
            2 => Query::Sum(rng.below(3)),
            3 => Query::FilterSum(CATS[rng.below(CATS.len())].to_string()),
            4 => Query::Wide(900),
            _ => Query::NameEq(rows[rng.below(rows.len())].name.clone()),
        })
        .collect()
}

pub(crate) fn build(layouts: &mut [Box<dyn Layout>], rows: &[Row]) -> Vec<f64> {
    layouts
        .iter_mut()
        .map(|l| {
            let touched: usize = rows.iter().map(|r| l.insert(r)).sum();
            l.finish();
            touched as f64 / rows.len() as f64
        })
        .collect()
}

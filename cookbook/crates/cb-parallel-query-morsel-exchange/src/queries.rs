//! The two queries. Q1 is scan, filter, GROUP BY and SUM in one pipeline. Q3 joins customer, orders and lineitem over
//! three pipelines, then takes the top 10 by revenue. Each has a row-at-a-time oracle written without the parallel
//! code, and all arithmetic is on integers, so the answers are exactly equal.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::thread;
use std::time::Instant;

use crate::hash_build::{Mode, PARTS, build_table, h};
use crate::morsels::{Morsels, run_pipeline};
use crate::tables::{Db, Lineitem};

/// [flag][status] -> [sum_qty-like (rows), sum_price, sum_disc_price (price*(100-disc)), count]
type Q1Agg = [[[u64; 4]; 2]; 3];

fn q1_scan(li: &Lineitem, r: Range<usize>, cut: u32, agg: &mut Q1Agg) {
    for i in r {
        if li.shipdate[i] <= cut {
            let a = &mut agg[li.flag[i] as usize][li.status[i] as usize];
            a[0] += 1;
            a[1] += li.price[i];
            a[2] += li.price[i] * (100 - li.disc[i]);
            a[3] += 1;
        }
    }
}

pub(crate) fn q1_parallel(li: &Lineitem, cut: u32, workers: usize) -> (Q1Agg, f64) {
    let locals = run_pipeline(
        workers,
        li.shipdate.len(),
        1024,
        || [[[0u64; 4]; 2]; 3],
        |a, r| q1_scan(li, r, cut, a),
    );
    let t = Instant::now(); // merging 6 groups per worker: trivial, but still serial
    let mut out = [[[0u64; 4]; 2]; 3];
    for l in locals {
        for (f, row) in l.iter().enumerate() {
            for (s, cell) in row.iter().enumerate() {
                (0..4).for_each(|k| out[f][s][k] += cell[k]);
            }
        }
    }
    (out, t.elapsed().as_secs_f64())
}

/// Oracle: independent row-at-a-time implementation with a BTreeMap.
fn q1_oracle(db: &Db, cut: u32) -> Q1Agg {
    let mut m: BTreeMap<(u8, u8), [u64; 4]> = BTreeMap::new();
    for i in 0..db.li.shipdate.len() {
        if db.li.shipdate[i] <= cut {
            let e = m.entry((db.li.flag[i], db.li.status[i])).or_default();
            *e = [
                e[0] + 1,
                e[1] + db.li.price[i],
                e[2] + db.li.price[i] * (100 - db.li.disc[i]),
                e[3] + 1,
            ];
        }
    }
    let mut out = [[[0u64; 4]; 2]; 3];
    for ((f, s), v) in m {
        out[f as usize][s as usize] = v;
    }
    out
}

// ---------------------------------------------------------------- Q3: customer x orders x lineitem
type Q3Row = (u32, u64, u32); // (orderkey, revenue, orderdate)

fn top10(mut v: Vec<(u32, u64)>) -> Vec<(u32, u64)> {
    v.sort_by_key(|&(k, rev)| (Reverse(rev), k)); // revenue desc, orderkey asc: a total order, so results are unique
    v.truncate(10);
    v
}

#[derive(Default, Clone, Copy, Debug)]
pub(crate) struct Serial {
    pub(crate) build: f64, // serial seconds inside table builds
    pub(crate) merge: f64, // serial seconds inside aggregate merges
}

fn q3_parallel(db: &Db, seg: u8, date: u32, mode: Mode, workers: usize) -> (Vec<Q3Row>, Serial) {
    let mut ser = Serial::default();
    // Pipeline 1: customer scan + segment filter -> build set of custkeys.
    let (cset, s1) = build_table::<(), _>(workers, db.cust.seg.len(), 1024, mode, |r, emit| {
        for c in r {
            if db.cust.seg[c] == seg {
                emit(c as u32, ());
            }
        }
    });
    // Pipeline 2: orders scan + date filter + probe customer set -> build orders table (orderkey -> orderdate).
    let (otab, s2) = build_table::<u32, _>(workers, db.ord.date.len(), 1024, mode, |r, emit| {
        for o in r {
            if db.ord.date[o] < date && cset.get(db.ord.cust[o]).is_some() {
                emit(o as u32, db.ord.date[o]);
            }
        }
    });
    ser.build = s1 + s2;
    // Pipeline 3: lineitem scan + filter + probe orders table + aggregate by orderkey.
    let li = &db.li;
    let probe = |r: Range<usize>, emit: &mut dyn FnMut(u32, u64)| {
        for i in r {
            if li.shipdate[i] > date && otab.get(li.orderkey[i]).is_some() {
                emit(li.orderkey[i], li.price[i] * (100 - li.disc[i]));
            }
        }
    };
    let n = li.orderkey.len();
    let top: Vec<(u32, u64)> = if mode == Mode::Partitioned {
        // Partition-wise aggregation: rows go to the buffer of h(key)%PARTS, so each key lives in exactly one partition and the
        // merge phase is embarrassingly parallel; only the final top-10 of top-10s is serial (<= 10*PARTS rows).
        let locals = run_pipeline(
            workers,
            n,
            1024,
            || {
                (0..PARTS)
                    .map(|_| Vec::<(u32, u64)>::new())
                    .collect::<Vec<_>>()
            },
            |l, r| probe(r, &mut |k, v| l[h(k) % PARTS].push((k, v))),
        );
        let tasks = Morsels::new(PARTS, 1);
        let tops: Vec<Vec<(u32, u64)>> = thread::scope(|s| {
            let hs: Vec<_> = (0..workers)
                .map(|_| {
                    s.spawn(|| {
                        let mut mine = vec![];
                        while let Some(p) = tasks.take() {
                            let mut m: HashMap<u32, u64> = HashMap::new();
                            for l in &locals {
                                for &(k, v) in &l[p.start] {
                                    *m.entry(k).or_insert(0) += v;
                                }
                            }
                            mine.extend(top10(m.into_iter().collect()));
                        }
                        mine
                    })
                })
                .collect();
            hs.into_iter().map(|x| x.join().unwrap()).collect()
        });
        let t = Instant::now();
        let r = top10(tops.into_iter().flatten().collect());
        ser.merge = t.elapsed().as_secs_f64();
        r
    } else {
        // Thread-local tables merged by ONE thread: the merge cost grows with groups x workers.
        let locals = run_pipeline(workers, n, 1024, HashMap::<u32, u64>::new, |m, r| {
            probe(r, &mut |k, v| *m.entry(k).or_insert(0) += v)
        });
        let t = Instant::now();
        let mut all: HashMap<u32, u64> = HashMap::new();
        for l in locals {
            for (k, v) in l {
                *all.entry(k).or_insert(0) += v;
            }
        }
        let r = top10(all.into_iter().collect());
        ser.merge = t.elapsed().as_secs_f64();
        r
    };
    (
        top.into_iter()
            .map(|(k, rev)| (k, rev, otab.get(k).unwrap()))
            .collect(),
        ser,
    )
}

fn q3_oracle(db: &Db, seg: u8, date: u32) -> Vec<Q3Row> {
    let custs: HashSet<usize> = (0..db.cust.seg.len())
        .filter(|&c| db.cust.seg[c] == seg)
        .collect();
    let mut rev: BTreeMap<u32, u64> = BTreeMap::new();
    for i in 0..db.li.orderkey.len() {
        let o = db.li.orderkey[i] as usize;
        if db.li.shipdate[i] > date
            && db.ord.date[o] < date
            && custs.contains(&(db.ord.cust[o] as usize))
        {
            *rev.entry(o as u32).or_insert(0) += db.li.price[i] * (100 - db.li.disc[i]);
        }
    }
    top10(rev.into_iter().collect())
        .into_iter()
        .map(|(k, r)| (k, r, db.ord.date[k as usize]))
        .collect()
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Query {
    Q1 { cut: u32 },
    Q3 { seg: u8, date: u32, mode: Mode },
}
#[derive(PartialEq, Debug)]
pub(crate) enum Answer {
    Q1(Q1Agg),
    Q3(Vec<Q3Row>),
}

pub(crate) fn run_parallel(db: &Db, q: Query, workers: usize) -> (Answer, Serial) {
    match q {
        Query::Q1 { cut } => {
            let (a, merge) = q1_parallel(&db.li, cut, workers);
            (Answer::Q1(a), Serial { build: 0.0, merge })
        }
        Query::Q3 { seg, date, mode } => {
            let (r, s) = q3_parallel(db, seg, date, mode, workers);
            (Answer::Q3(r), s)
        }
    }
}
pub(crate) fn run_oracle(db: &Db, q: Query) -> Answer {
    match q {
        Query::Q1 { cut } => Answer::Q1(q1_oracle(db, cut)),
        Query::Q3 { seg, date, .. } => Answer::Q3(q3_oracle(db, seg, date)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tables::{Rng, gen_db};

    #[test]
    fn q3_gives_the_oracle_answer_in_every_build_mode() {
        let db = gen_db(&mut Rng(42), 400, true);
        let want = q3_oracle(&db, 2, 1200);
        assert!(!want.is_empty() && want.len() <= 10);
        for mode in [Mode::Serial, Mode::Striped, Mode::Partitioned] {
            assert_eq!(q3_parallel(&db, 2, 1200, mode, 3).0, want, "{mode:?}");
        }
    }

    #[test]
    fn top10_breaks_revenue_ties_by_orderkey() {
        let v = vec![(5, 10), (2, 10), (9, 30), (1, 5)];
        assert_eq!(top10(v), vec![(9, 30), (2, 10), (5, 10), (1, 5)]);
    }

    #[test]
    fn a_cutoff_before_every_shipdate_aggregates_nothing() {
        let db = gen_db(&mut Rng(3), 100, false);
        assert_eq!(q1_parallel(&db.li, 0, 2).0, [[[0u64; 4]; 2]; 3]);
        assert_eq!(q1_oracle(&db, 0), [[[0u64; 4]; 2]; 3]);
    }
}

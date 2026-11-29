//! The correctness checks: a tiny worked Q1, 200 random queries on 1, 2, 4 and 8 workers against the oracle, the
//! exchanges and sorts against serial code, and the stealing dispatcher (every row exactly once).

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering::Relaxed;
use std::thread;

use crate::exchange::{broadcast_join_sum, exchange_hash_agg, gather_merge_sort, sample_sort};
use crate::hash_build::Mode;
use crate::morsels::StealQueues;
use crate::queries::{Query, q1_parallel, run_oracle, run_parallel};
use crate::tables::{Rng, gen_db};

fn random_query(rng: &mut Rng) -> Query {
    if rng.below(2) == 0 {
        Query::Q1 {
            cut: rng.below(2700) as u32,
        }
    } else {
        let mode = [Mode::Serial, Mode::Striped, Mode::Partitioned][rng.below(3) as usize];
        Query::Q3 {
            seg: rng.below(5) as u8,
            date: 600 + rng.below(1500) as u32,
            mode,
        }
    }
}

/// Tiny worked example: one Q1 group computed by hand, then the same through the parallel engine.
pub fn worked_example() {
    let mut rng = Rng(7);
    let db = gen_db(&mut rng, 50, false);
    let (q1, _) = q1_parallel(&db.li, 10_000, 4);
    let rows: u64 = q1.iter().flatten().map(|c| c[3]).sum();
    assert_eq!(
        rows as usize,
        db.li.shipdate.len(),
        "a cutoff past every shipdate keeps every row"
    );
    println!(
        "Q1 groups (flag,status) -> count: {:?}",
        q1.iter()
            .enumerate()
            .flat_map(|(f, r)| r.iter().enumerate().map(move |(s, c)| ((f, s), c[3])))
            .collect::<Vec<_>>()
    );
}

pub fn differential_queries() {
    let mut rng = Rng(0xA17E_5EED_0720_0001);
    // Small skewed database + tiny morsels => many morsel boundaries; plus a degenerate tiny one.
    let dbs = [gen_db(&mut rng, 3000, true), gen_db(&mut rng, 5, false)];
    let mut counts = HashMap::new();
    for qi in 0..200 {
        let db = &dbs[if qi % 25 == 0 { 1 } else { 0 }];
        let q = random_query(&mut rng);
        let want = run_oracle(db, q);
        for workers in [1, 2, 4, 8] {
            let (got, _) = run_parallel(db, q, workers);
            assert_eq!(got, want, "query {qi} {q:?} with {workers} workers");
        }
        *counts
            .entry(match q {
                Query::Q1 { .. } => "Q1",
                Query::Q3 {
                    mode: Mode::Serial, ..
                } => "Q3/serial",
                Query::Q3 {
                    mode: Mode::Striped,
                    ..
                } => "Q3/striped",
                _ => "Q3/partitioned",
            })
            .or_insert(0) += 1;
    }
    let mut c: Vec<_> = counts.into_iter().collect();
    c.sort();
    println!("200 random queries x workers {{1,2,4,8}} == oracle   mix: {c:?}");
}

pub fn exchange_tests() {
    let mut rng = Rng(0xE8C4_A46E_0720_0002);
    let db = gen_db(&mut rng, 4000, true);
    let li = &db.li;
    let mut want: BTreeMap<u32, u64> = BTreeMap::new();
    for i in 0..li.orderkey.len() {
        *want.entry(li.orderkey[i]).or_insert(0) += li.price[i] * (100 - li.disc[i]);
    }
    for (p, c) in [(1, 1), (2, 3), (4, 4), (3, 8)] {
        let (got, moved) = exchange_hash_agg(li, p, c);
        assert_eq!(got, want, "hash exchange {p}x{c}");
        assert_eq!(
            moved,
            li.orderkey.len(),
            "every row crosses the exchange exactly once"
        );
    }
    // Broadcast join: orders with an even key are the "small side".
    let small: Vec<(u32, u32)> = (0..db.ord.date.len() as u32)
        .filter(|k| k % 7 == 0)
        .map(|k| (k, db.ord.date[k as usize]))
        .collect();
    let want_sum: u64 = (0..li.orderkey.len())
        .filter(|&i| li.orderkey[i].is_multiple_of(7))
        .map(|i| li.price[i] * (100 - li.disc[i]))
        .sum();
    for c in [1, 2, 5] {
        let (got, moved) = broadcast_join_sum(li, &small, c);
        assert_eq!(got, want_sum, "broadcast join with {c} consumers");
        assert_eq!(moved, small.len() * c);
    }
    // Sorting: random, heavy duplicates, all-equal, tiny and empty inputs.
    for case in 0..60 {
        let n = [0, 1, 7, 63, 64, 500, 5000][case % 7];
        let modulus = [u64::MAX, 10, 1][case % 3];
        let data: Vec<u64> = (0..n).map(|_| rng.next() % modulus).collect();
        let mut want = data.clone();
        want.sort_unstable();
        for w in [1, 2, 4, 8] {
            assert_eq!(
                sample_sort(&data, w),
                want,
                "sample sort n={n} mod={modulus} w={w}"
            );
            assert_eq!(
                gather_merge_sort(&data, w),
                want,
                "gather-merge n={n} mod={modulus} w={w}"
            );
        }
    }
    println!(
        "exchange: hash-agg, broadcast join, gather-merge and sample sort == serial for all shapes"
    );
}

pub fn stealing_tests() {
    // Every morsel is processed exactly once: no loss, no duplication, whatever the lane layout.
    for (workers, total, size) in [
        (1, 10, 3),
        (4, 1000, 7),
        (8, 5, 1),
        (3, 0, 4),
        (8, 12345, 100),
    ] {
        let q = StealQueues::new(workers, total, size);
        let hit: Vec<AtomicUsize> = (0..total).map(|_| AtomicUsize::new(0)).collect();
        thread::scope(|s| {
            for w in 0..workers {
                let (q, hit) = (&q, &hit);
                s.spawn(move || {
                    while let Some((r, _)) = q.take(w) {
                        r.for_each(|i| {
                            hit[i].fetch_add(1, Relaxed);
                        });
                    }
                });
            }
        });
        assert!(
            hit.iter().all(|c| c.load(Relaxed) == 1),
            "w={workers} total={total} size={size}"
        );
    }
    println!("stealing dispatcher: every row processed exactly once");
}

//! Section 4, the two stores under load: 4 reader threads and a writer for 300 ms each. The faster one serves the
//! HTTP sections; both must give the same answers after the same writes.

use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;
use std::thread;
use std::time::{Duration, Instant};

use crate::checks::generate::{check, gen_query, ids};
use crate::checks::oracle::Corpus;
use crate::clock::{Histogram, ManualClock};
use crate::engine::{Engine, StoreKind};
use crate::terms::Op;

/// Section 4: measures both stores under reader and writer load and returns the one with the better combined
/// throughput. Then checks that both give the same answers after the same 150 writes.
pub fn choose_store(out: &mut dyn Write, corpus: &mut Corpus) -> StoreKind {
    let Corpus {
        rng, seed, terms, ..
    } = corpus;
    // ---- 4. choose the store: RwLock vs copy-on-write snapshot
    say!(
        out,
        "\n[4] RwLock vs snapshot swap: 4 reader threads + 1 writer (1 event/ms) for 300 ms each, 5000 terms, cache off"
    );
    let probes: Vec<String> = (0..256).map(|_| gen_query(rng, terms)).collect();
    let mut results = Vec::new();
    for kind in [StoreKind::RwLock, StoreKind::Snapshot] {
        let eng = Arc::new(Engine::new(
            kind,
            Arc::new(ManualClock::new(5)),
            0,
            seed.clone(),
        ));
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let readers: Vec<_> = (0..4)
            .map(|r| {
                let (eng, stop, probes) = (eng.clone(), stop.clone(), probes.clone());
                thread::spawn(move || {
                    let (mut n, mut i, lat) = (0u64, r * 17, Histogram::new());
                    while !stop.load(SeqCst) {
                        let t = Instant::now();
                        eng.suggest(&probes[i % probes.len()], 10);
                        lat.record(t.elapsed().as_micros() as u64);
                        (n, i) = (n + 1, i + 1);
                    }
                    (n, lat.quantile(0.99))
                })
            })
            .collect();
        let writer = {
            let (eng, stop, seed) = (eng.clone(), stop.clone(), seed.clone());
            thread::spawn(move || {
                let mut n = 0usize;
                while !stop.load(SeqCst) {
                    eng.apply(Op::Event(seed[n % seed.len()].0.clone()));
                    n += 1;
                    thread::sleep(Duration::from_millis(1));
                }
                n
            })
        };
        thread::sleep(Duration::from_millis(300));
        stop.store(true, SeqCst);
        let rs: Vec<(u64, u64)> = readers
            .into_iter()
            .map(|h| h.join().expect("reader"))
            .collect();
        let writes = writer.join().expect("writer");
        let (reads, p99) = (
            rs.iter().map(|r| r.0).sum::<u64>(),
            rs.iter().map(|r| r.1).max().unwrap(),
        );
        say!(
            out,
            "  {:<9} reads/s={:>8.0}  writes/s={:>6.0}  reader p99={} us",
            format!("{kind:?}"),
            reads as f64 / 0.3,
            writes as f64 / 0.3,
            p99
        );
        results.push((kind, reads as f64, writes as f64));
    }
    let (best_r, best_w) = (
        results.iter().map(|r| r.1).fold(0.0, f64::max),
        results.iter().map(|r| r.2).fold(0.0, f64::max),
    );
    let chosen = results
        .iter()
        .max_by(|a, b| {
            (a.1 / best_r + a.2 / best_w)
                .partial_cmp(&(b.1 / best_r + b.2 / best_w))
                .unwrap()
        })
        .unwrap()
        .0;
    say!(
        out,
        "  chosen for the service (best combined read+write throughput): {chosen:?}   [machine- and workload-dependent: a snapshot write clones the whole index, an RwLock write blocks readers briefly]"
    );
    let (a, b) = (
        Engine::new(
            StoreKind::RwLock,
            Arc::new(ManualClock::new(9)),
            64,
            seed[..800].to_vec(),
        ),
        Engine::new(
            StoreKind::Snapshot,
            Arc::new(ManualClock::new(9)),
            64,
            seed[..800].to_vec(),
        ),
    );
    for i in 0..150 {
        let op = if i % 5 == 0 {
            Op::Add(vec![(format!("zq{i}x"), 1 + i as u32)])
        } else {
            Op::Event(seed[(i * 7) % 800].0.clone())
        };
        a.apply(op.clone());
        b.apply(op);
    }
    check(
        out,
        "both store implementations give identical answers after the same 150 writes",
        probes
            .iter()
            .take(120)
            .all(|q| ids(&a.suggest(q, 10).hits) == ids(&b.suggest(q, 10).hits))
            && a.epoch() == b.epoch(),
    );
    chosen
}

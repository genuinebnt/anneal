//! The model test: thousands of seeded random operations on the store and on a plain `BTreeMap`, with crashes and
//! torn records in between, compared after every read and once more at the end.

use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::path::Path;

use crate::checks::support::{Rng, check_blooms, rand_key};
use crate::error::Result;
use crate::record::Key;
use crate::store::Store;

struct LastMutation {
    key: Key,
    prev: Option<Vec<u8>>,
    before: u64,
    after: u64,
}

#[derive(Default, Debug)]
struct Tally {
    crashes: usize,
    torn: usize,
    flushes: usize,
    compactions: usize,
    max_tables: usize,
    fp: usize,
    probes: usize,
}

fn model_test(dir: &Path, seed: u64, ops: usize) -> Result<(Store, Tally)> {
    const THRESHOLD: usize = 1500; // tiny on purpose: forces many flushes and tables
    let (mut rng, mut tally) = (Rng(seed), Tally::default());
    let mut store = Store::open(dir, THRESHOLD)?;
    let mut model: BTreeMap<Key, Vec<u8>> = BTreeMap::new();
    let mut last: Option<LastMutation> = None;
    for _ in 0..ops {
        let key = rand_key(&mut rng);
        let (prev, before) = (model.get(&key).cloned(), store.wal_len());
        match rng.below(100) {
            // 45 in 100 put, 20 in 100 delete
            0..65 => {
                if rng.below(45 + 20) < 45 {
                    let val: Vec<u8> = (0..rng.below(60)).map(|_| rng.next() as u8).collect();
                    store.put(&key, &val)?;
                    model.insert(key.clone(), val);
                } else {
                    store.delete(&key)?;
                    model.remove(&key);
                }
                // only a record still sitting in the WAL (no flush happened) can be torn by a crash
                let after = store.wal_len();
                last = (after > before).then_some(LastMutation {
                    key,
                    prev,
                    before,
                    after,
                });
            }
            65..85 => assert_eq!(store.get(&key)?, model.get(&key).cloned(), "get {key:?}"),
            85..90 => {
                let (mut a, mut b) = (rand_key(&mut rng), rand_key(&mut rng));
                if a > b {
                    std::mem::swap(&mut a, &mut b);
                }
                let want: Vec<_> = model
                    .range(a.clone()..b.clone())
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                assert_eq!(store.scan(&a, &b)?, want, "scan {a:?}..{b:?}");
            }
            90..93 => {
                store.flush()?;
                (tally.flushes, last) = (tally.flushes + 1, None);
            }
            93..95 => {
                let n = store.tables.len();
                store.compact()?;
                if n >= 2 {
                    assert!(
                        store.tables.len() < n,
                        "compaction must reduce the file count"
                    );
                    assert_eq!(
                        store.sst_files_on_disk()?,
                        store.tables.len(),
                        "old files deleted"
                    );
                }
                (tally.compactions, last) = (tally.compactions + 1, None);
            }
            95..99 => {
                drop(store); // crash: no flush, no goodbye
                let mut expect_wal = None;
                if let Some(l) = last.take().filter(|_| rng.below(2) == 0) {
                    // tear the last record only: cut 1..=4 bytes off its end (never into earlier records)
                    let cut = 1 + rng.below(4.min((l.after - l.before - 1) as usize)) as u64;
                    OpenOptions::new()
                        .write(true)
                        .open(dir.join("wal.log"))?
                        .set_len(l.after - cut)?;
                    match l.prev {
                        Some(v) => model.insert(l.key, v),
                        None => model.remove(&l.key),
                    };
                    (expect_wal, tally.torn) = (Some(l.before), tally.torn + 1);
                }
                store = Store::open(dir, THRESHOLD)?;
                if let Some(len) = expect_wal {
                    assert_eq!(store.wal_len(), len, "recovery truncates the torn record");
                }
                (tally.crashes, last) = (tally.crashes + 1, None);
            }
            _ => {
                let (fp, probes) = check_blooms(&store)?;
                (tally.fp, tally.probes) = (tally.fp + fp, tally.probes + probes);
            }
        }
        tally.max_tables = tally.max_tables.max(store.tables.len());
    }
    // final audit: reopen cleanly and compare everything
    drop(store);
    let mut store = Store::open(dir, THRESHOLD)?;
    let all = store.scan(b"", b"\xff")?;
    assert_eq!(
        all,
        model
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<Vec<_>>(),
        "final scan"
    );
    for i in 0..200 {
        let k = format!("k{i:03}").into_bytes();
        assert_eq!(store.get(&k)?, model.get(&k).cloned(), "final get {k:?}");
    }
    let (fp, probes) = check_blooms(&store)?;
    (tally.fp, tally.probes) = (tally.fp + fp, tally.probes + probes);
    Ok((store, tally))
}

/// The model test for three seeds of 7000 operations each, then a final compaction of the last store, and the
/// totals the run must reach. Returns the two lines the binary prints.
pub fn check_models(dir: &Path) -> Result<Vec<String>> {
    let (mut total, mut final_store) = (Tally::default(), None);
    for seed in [0xC0FFEE_u64, 0xBADC0DE, 0x5EED_1234] {
        let (store, t) = model_test(&dir.join(format!("model{seed}")), seed, 7000)?;
        total.crashes += t.crashes;
        total.torn += t.torn;
        total.flushes += t.flushes;
        total.compactions += t.compactions;
        total.max_tables = total.max_tables.max(t.max_tables);
        (total.fp, total.probes) = (total.fp + t.fp, total.probes + t.probes);
        final_store = Some(store);
    }
    let mut store = final_store.expect("ran at least one seed");
    let before = store.tables.len();
    store.compact()?;
    assert!(store.tables.len() <= 1 && (before < 2 || store.tables.len() < before));
    assert!(
        total.crashes > 50 && total.torn > 10,
        "crash paths exercised: {total:?}"
    );
    assert!(
        total.flushes > 50 && total.compactions > 50 && total.max_tables >= 3,
        "{total:?}"
    );
    assert!(store.stats.bloom_skips + store.stats.table_reads > 0);
    let fp_rate = total.fp as f64 / total.probes as f64;
    assert!(
        fp_rate < 0.05,
        "bloom false-positive rate too high: {fp_rate}"
    );
    Ok(vec![
        format!("model test: 3 seeds x 7000 ops OK; {total:?}"),
        format!(
            "bloom false-positive rate {:.2}% (no false negatives); final compaction {before} -> {} table(s)",
            fp_rate * 100.0,
            store.tables.len()
        ),
    ])
}

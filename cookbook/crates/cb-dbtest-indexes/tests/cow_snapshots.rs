//! Shape 4: snapshot isolation of a copy-on-write tree. A reader that holds a version must see exactly that version
//! forever, however many later transactions rewrite and recycle pages, and the page accounting must stay exact.
use cow_btree::tree::Db;
use dbtest_kit::Rng;
use std::collections::BTreeMap;

#[test]
fn old_snapshots_never_change_and_pages_are_never_leaked() {
    for seed in 0..15u64 {
        let mut db = Db::create();
        let mut r = Rng::new(seed);
        let mut model: BTreeMap<u64, u64> = BTreeMap::new();
        let mut held: Vec<(cow_btree::tree::Snapshot, BTreeMap<u64, u64>)> = Vec::new();
        for round in 0..60u64 {
            let ops: Vec<(u64, Option<u64>)> = (0..r.range(1, 8)).map(|i| (r.below(50), if r.chance(70) { Some(round * 100 + i) } else { None })).collect();
            db.write(|t| {
                for (k, v) in &ops {
                    match v {
                        Some(v) => t.put(*k, *v),
                        None => {
                            t.delete(*k);
                        }
                    }
                }
            });
            for (k, v) in &ops {
                match v {
                    Some(v) => model.insert(*k, *v),
                    None => model.remove(k),
                };
            }
            db.check().unwrap_or_else(|e| panic!("seed {seed} round {round}: {e}"));
            assert_eq!(db.range(0, 1000), model.iter().map(|(a, b)| (*a, *b)).collect::<Vec<_>>());
            if r.chance(25) {
                held.push((db.begin_read(), model.clone()));
            }
            if r.chance(15) && !held.is_empty() {
                held.remove(r.below(held.len() as u64) as usize); // release a reader: its pages become reusable
            }
            for (snap, frozen) in &held {
                assert_eq!(snap.range(&db, 0, 1000), frozen.iter().map(|(a, b)| (*a, *b)).collect::<Vec<_>>(), "seed {seed} round {round}: snapshot {} changed", snap.txid);
            }
        }
    }
}

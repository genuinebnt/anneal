use cow_btree::tree::*;
use std::collections::BTreeMap;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn it_matches_a_btreemap_through_random_transactions() {
    for seed in 1..=20u64 {
        let mut rng = Rng(seed * 7919);
        let mut db = Db::create();
        let mut model: BTreeMap<u64, u64> = BTreeMap::new();
        for _ in 0..60 {
            db.write(|t| {
                for _ in 0..(rng.next() % 40) {
                    let k = rng.next() % 300;
                    if rng.next().is_multiple_of(3) {
                        assert_eq!(t.delete(k), model.remove(&k).is_some());
                    } else {
                        let v = rng.next() % 1000 + 1;
                        t.put(k, v);
                        model.insert(k, v);
                    }
                }
            });
            db.check().unwrap_or_else(|e| panic!("seed {seed}: {e}"));
            assert_eq!(db.range(0, u64::MAX), model.iter().map(|(k, v)| (*k, *v)).collect::<Vec<_>>(), "seed {seed}");
        }
        for (k, v) in &model {
            assert_eq!(db.get(*k), Some(*v));
        }
        assert_eq!(db.get(301), None);
    }
}

#[test]
fn a_range_scan_returns_exactly_the_keys_in_range() {
    let mut db = Db::create();
    db.write(|t| (0..500).for_each(|k| t.put(k * 2, k)));
    let r = db.range(100, 140);
    assert_eq!(r.iter().map(|e| e.0).collect::<Vec<_>>(), (50..70).map(|k| k * 2).collect::<Vec<_>>());
    assert!(db.range(2000, 3000).is_empty());
    assert!(db.stats().height >= 3);
}

#[test]
fn deleting_everything_returns_an_empty_tree_and_frees_the_pages() {
    let mut db = Db::create();
    db.write(|t| (0..400).for_each(|k| t.put(k, 1)));
    db.write(|t| (0..400).for_each(|k| assert!(t.delete(k))));
    assert!(db.range(0, u64::MAX).is_empty());
    assert_eq!(db.stats().height, 0);
    db.check().unwrap();
}

#[test]
fn a_transaction_that_changes_nothing_copies_nothing() {
    let mut db = Db::create();
    db.write(|t| (0..50).for_each(|k| t.put(k, k + 1)));
    let before = db.disk.writes;
    db.write(|t| assert!(!t.delete(9999)));
    // only the freelist chain and the meta page are written, no tree page
    assert!(db.disk.writes - before <= 3, "{} writes", db.disk.writes - before);
}

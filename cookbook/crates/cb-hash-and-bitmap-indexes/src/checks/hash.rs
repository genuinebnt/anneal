//! Both dynamic hash indexes against `HashMap`, with their structural invariants, and how they grow to 50 000 keys.

use std::collections::HashMap;

use crate::extendible::Extendible;
use crate::linear::Linear;
use crate::{DynHash, Item, Rng};

fn differential_hash<H: DynHash>(name: &str, h: &mut H, rng: &mut Rng) {
    let mut model: HashMap<u64, u64> = HashMap::new();
    let (mut ins, mut del, mut hits) = (0, 0, 0);
    for step in 0..30_000u64 {
        // First half grows (mostly inserts), second half churns (deletes dominate then balance).
        let del_pct = if step < 15_000 { 15 } else { 55 };
        let k = rng.below(6_000);
        match rng.below(100) {
            r if r < del_pct => {
                assert_eq!(h.remove(k), model.remove(&k), "remove {k}");
                del += 1;
            }
            r if r < del_pct + 45 => {
                assert_eq!(h.insert(k, step), model.insert(k, step), "insert {k}");
                ins += 1;
            }
            _ => {
                assert_eq!(h.get(k), model.get(&k).copied(), "get {k}");
                hits += usize::from(model.contains_key(&k));
            }
        }
        assert_eq!(h.len(), model.len());
        if step % 500 == 0 {
            h.check();
        }
    }
    h.check();
    // Drain phase: delete ~95% of the survivors so merges / reverse splits and directory shrinking run too.
    let mut keys: Vec<u64> = model.keys().copied().collect();
    keys.sort_unstable();
    for (i, k) in keys.iter().take(keys.len() * 95 / 100).enumerate() {
        assert_eq!(h.remove(*k), model.remove(k));
        if i % 200 == 0 {
            h.check();
        }
    }
    h.check();
    let mut got = h.items();
    got.sort_unstable();
    let mut want: Vec<Item> = model.into_iter().collect();
    want.sort_unstable();
    assert_eq!(got, want, "final contents");
    println!(
        "{name}: 30000 ops ({ins} inserts, {del} deletes, {hits} lookup hits) match HashMap, then drained 95%; final size {}",
        want.len()
    );
}

fn growth_stats(rng: &mut Rng) {
    const N: u64 = 50_000;
    println!("\ngrowth to {N} distinct keys (page capacity 32 entries):");
    let mut ext = Extendible::new(32);
    let mut lin = Linear::new(32);
    for i in 0..N {
        let k = rng.next();
        ext.insert(k, i);
        lin.insert(k, i);
    }
    ext.check();
    lin.check();
    let ext_util = ext.len as f64 / (ext.live_buckets() * ext.cap) as f64;
    let lin_util = lin.len as f64 / (lin.pages() * lin.cap) as f64;
    println!(
        "  extendible: {} buckets, directory {} slots (global depth {}), {} splits, {} doublings, utilisation {:.1}%",
        ext.live_buckets(),
        ext.dir.len(),
        ext.gd,
        ext.splits,
        ext.doublings,
        100.0 * ext_util
    );
    let sample: Vec<u64> = (0..2000).map(|_| rng.next()).collect(); // mostly misses: the worst case, scans whole chains
    let keys: Vec<u64> = ext.items().iter().step_by(25).map(|it| it.0).collect();
    let avg = |ks: &[u64]| {
        ks.iter().map(|&k| lin.lookup_pages(k)).sum::<usize>() as f64 / ks.len() as f64
    };
    println!(
        "  linear:     {} buckets + {} overflow pages, {} splits, utilisation {:.1}%, avg page reads: hit {:.3}, miss {:.3}",
        lin.buckets.len(),
        lin.overflow_pages(),
        lin.splits,
        100.0 * lin_util,
        avg(&keys),
        avg(&sample)
    );
    let btree_height = (N as f64).log(100.0).ceil();
    println!(
        "  page reads per point lookup: extendible 1 (directory in RAM), linear ~{:.2}, B+tree with fanout 100 ~{btree_height} (root cached: {})",
        avg(&keys),
        btree_height - 1.0
    );
    // Classic result: both settle near ln 2 = 69% (extendible) and the configured load factor (linear).
    assert!(
        (0.55..0.85).contains(&ext_util),
        "extendible utilisation ~ ln2"
    );
    assert!((0.55..0.85).contains(&lin_util));
    assert!(
        avg(&keys) < 1.2,
        "linear hashing keeps chains short on hits"
    );
}

/// Extendible hashing with page capacity 8 against `HashMap`; splits and merges must both run.
pub fn check_extendible(rng: &mut Rng) {
    let mut ext = Extendible::new(8);
    differential_hash("extendible hashing (page cap 8)", &mut ext, rng);
    println!(
        "  splits {}, doublings {}, merges {}, final directory 2^{} = {} slots over {} buckets",
        ext.splits,
        ext.doublings,
        ext.merges,
        ext.gd,
        ext.dir.len(),
        ext.live_buckets()
    );
    assert!(
        ext.splits > 100 && ext.merges > 10,
        "test must exercise split and merge"
    );
}

/// Linear hashing with page capacity 8 against `HashMap`.
pub fn check_linear(rng: &mut Rng) {
    let mut lin = Linear::new(8);
    differential_hash("linear hashing (page cap 8)", &mut lin, rng);
    println!(
        "  splits {}, merges {}, final {} buckets (+{} overflow pages), level {}, split pointer {}",
        lin.splits,
        lin.merges,
        lin.buckets.len(),
        lin.overflow_pages(),
        lin.level,
        lin.next
    );
    assert!(lin.splits > 100 && lin.merges > 10);
}

/// Growth to 50 000 distinct keys: buckets, splits, page utilisation and page reads per lookup.
pub fn check_growth(rng: &mut Rng) {
    growth_stats(rng);
}

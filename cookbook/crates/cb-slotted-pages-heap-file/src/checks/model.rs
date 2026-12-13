//! The model test: random inserts, deletes, updates and reads against a `HashMap<Rid, Vec<u8>>`, with the invariants
//! checked as it goes. Then the same workload on the simulated disk and on a real file must agree byte for byte.

use std::collections::HashMap;

use crate::checks::random::{Rng, digest, gen_data};
use crate::heap::{HeapFile, Placement};
use crate::page::compactions;
use crate::record::Rid;
use crate::store::{FileDisk, PageStore, SimDisk};

/// Random operations against a HashMap oracle; returns a digest of every observable result (for cross-backend equality).
fn model_test<D: PageStore>(heap: &mut HeapFile<D>, ops: usize, seed: u64) -> u64 {
    let mut rng = Rng(seed);
    let mut model: HashMap<Rid, Vec<u8>> = HashMap::new();
    let mut keys: Vec<Rid> = Vec::new();
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for step in 0..ops {
        let r = rng.below(100);
        let touched: u32;
        if r < 35 || keys.is_empty() {
            let data = gen_data(&mut rng);
            let rid = heap.insert(&data).unwrap();
            assert!(
                model.insert(rid, data).is_none(),
                "rid {rid:?} handed out twice while live"
            );
            keys.push(rid);
            h = digest(h, &[rid.page as u8, rid.slot as u8]);
            touched = rid.page;
        } else if r < 55 {
            let rid = keys.swap_remove(rng.below(keys.len()));
            assert!(heap.delete(rid).unwrap());
            model.remove(&rid);
            assert_eq!(heap.read(rid).unwrap(), None, "deleted rid still readable");
            touched = rid.page;
        } else if r < 80 {
            let rid = keys[rng.below(keys.len())];
            let data = gen_data(&mut rng);
            assert!(heap.update(rid, &data).unwrap());
            model.insert(rid, data); // same key: the rid never changes on update
            touched = rid.page;
        } else {
            let rid = keys[rng.below(keys.len())];
            let got = heap.read(rid).unwrap();
            assert_eq!(got.as_ref(), model.get(&rid));
            h = digest(h, got.as_deref().unwrap());
            touched = rid.page;
        }
        heap.check_page(touched);
        if step % 1000 == 999 {
            heap.check_all();
            let scanned: HashMap<Rid, Vec<u8>> = heap.scan().unwrap().into_iter().collect();
            assert_eq!(scanned, model, "scan differs from the model at step {step}");
        }
    }
    for (rid, v) in &model {
        assert_eq!(heap.read(*rid).unwrap().as_ref(), Some(v));
    }
    heap.check_all();
    h
}

/// The model test on the simulated disk: 30000 random operations, then the space, IO and update statistics.
pub fn model_check() {
    let c0 = compactions();
    let mut heap = HeapFile::new(SimDisk::default(), Placement::Directory);
    let sim_digest = model_test(&mut heap, 30_000, 0x5eed_0001);
    let (sl, ov, payload, holes, total) = heap.space();
    let (r, w) = heap.disk.io();
    let compactions = compactions() - c0;
    println!(
        "slotted pages={sl} overflow pages={ov} payload={payload}B of {total}B ({:.1}% utilised, {holes}B holes) io: {r} reads {w} writes",
        100.0 * payload as f64 / total as f64
    );
    println!(
        "stats: {:?}, in-page compactions: {compactions}",
        heap.stats
    );
    assert!(
        heap.stats.forwarded > 100
            && heap.stats.in_place > 1000
            && heap.stats.overflow_values > 50
            && heap.stats.collapsed > 0
    );
    assert!(compactions > 100);
    let _ = sim_digest;
}

/// The same 4000 operations on the simulated disk and on a real file: identical rids, data and IO counts.
pub fn backends_agree() {
    let mut a = HeapFile::new(SimDisk::default(), Placement::Directory);
    let mut b = HeapFile::new(FileDisk::create("model"), Placement::Directory);
    let da = model_test(&mut a, 4000, 0x5eed_0002);
    let db = model_test(&mut b, 4000, 0x5eed_0002);
    assert_eq!(da, db, "both backends must behave identically");
    assert_eq!(a.disk.io(), b.disk.io());
    assert_eq!(a.scan().unwrap(), b.scan().unwrap());
    println!(
        "4000 ops: identical rids, data and IO counts ({:?}) on both backends; digest {da:016x}",
        a.disk.io()
    );
}

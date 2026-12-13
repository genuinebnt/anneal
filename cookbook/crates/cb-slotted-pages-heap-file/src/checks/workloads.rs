//! The tables: the three placement strategies on the same workload, and space utilisation by workload.

use crate::checks::random::Rng;
use crate::heap::{HeapFile, Placement};
use crate::page::compactions;
use crate::record::Rid;
use crate::store::{PageStore, SimDisk};

pub fn placement_demo() {
    println!(
        "\n--- placement strategies: 4000 variable inserts, delete 60%, then 2000 more inserts ---"
    );
    println!(
        "{:<12} {:>7} {:>9} {:>10} {:>10} {:>10}",
        "placement", "pages", "util %", "page reads", "page writes", "holes B"
    );
    let mut results = Vec::new();
    for pl in [
        Placement::Directory,
        Placement::LinkedList,
        Placement::AppendOnly,
    ] {
        let mut heap = HeapFile::new(SimDisk::default(), pl);
        let mut rng = Rng(99);
        let mut rids: Vec<Rid> = (0..4000)
            .map(|_| heap.insert(&rng.var_bytes(10, 100)).unwrap())
            .collect();
        for _ in 0..2400 {
            let i = rng.below(rids.len());
            heap.delete(rids.swap_remove(i)).unwrap();
        }
        let mut again: Vec<Rid> = (0..2000)
            .map(|_| heap.insert(&rng.var_bytes(10, 100)).unwrap())
            .collect();
        rids.append(&mut again);
        heap.check_all();
        let (sl, ov, payload, holes, total) = heap.space();
        let (r, w) = heap.disk.io();
        let name = match pl {
            Placement::Directory => "directory",
            Placement::LinkedList => "linked-list",
            Placement::AppendOnly => "append-only",
        };
        println!(
            "{name:<12} {:>7} {:>8.1}% {r:>10} {w:>10} {holes:>10}",
            sl + ov,
            100.0 * payload as f64 / total as f64
        );
        results.push((pl, sl, r, rids));
    }
    let (dir, ll, ao) = (&results[0], &results[1], &results[2]);
    assert_eq!(
        dir.3, ll.3,
        "linked list and directory both do first-fit: identical rids"
    );
    assert!(
        ll.2 > 5 * dir.2,
        "walking the chain costs far more reads than the directory ({} vs {})",
        ll.2,
        dir.2
    );
    assert!(
        ao.1 > dir.1,
        "append-only wastes the space freed by deletes"
    );
}

pub fn workload_table() {
    println!("\n--- space utilisation and fragmentation by workload (512-byte pages) ---");
    println!(
        "{:<34} {:>6} {:>8} {:>9} {:>9}",
        "workload", "pages", "util %", "holes B", "compacts"
    );
    let report = |name: &str, heap: &mut HeapFile<SimDisk>, c0: u64| {
        let (sl, ov, payload, holes, total) = heap.space();
        let c = compactions() - c0;
        println!(
            "{name:<34} {:>6} {:>7.1}% {holes:>9} {c:>9}",
            sl + ov,
            100.0 * payload as f64 / total as f64
        );
        100.0 * payload as f64 / total as f64
    };
    let new = || HeapFile::new(SimDisk::default(), Placement::Directory);
    let mut rng = Rng(5);

    let c0 = compactions();
    let mut h = new();
    for _ in 0..3000 {
        h.insert(&[7; 40]).unwrap();
    }
    let fixed = report("insert 3000 x 40B", &mut h, c0);

    let c0 = compactions();
    let mut h = new();
    let mut rids: Vec<Rid> = (0..3000)
        .map(|_| h.insert(&rng.var_bytes(5, 110)).unwrap())
        .collect();
    let var = report("insert 3000 x 5..115B", &mut h, c0);

    let c0 = compactions();
    for _ in 0..1800 {
        let i = rng.below(rids.len());
        h.delete(rids.swap_remove(i)).unwrap();
    }
    let churn = report("... then delete 60% (no compaction)", &mut h, c0);

    let c0 = compactions();
    for _ in 0..1800 {
        rids.push(h.insert(&rng.var_bytes(5, 110)).unwrap());
    }
    report("... then insert 1800 more", &mut h, c0);

    let c0 = compactions();
    let mut h2 = new();
    let rids2: Vec<Rid> = (0..3000)
        .map(|_| h2.insert(&rng.bytes(20)).unwrap())
        .collect();
    for r in &rids2 {
        h2.update(*r, &rng.bytes(60)).unwrap();
    }
    report("grow every tuple 20B -> 60B", &mut h2, c0);
    println!(
        "    (forwarded {} of {} grown tuples, {} grew in place)",
        h2.stats.forwarded,
        rids2.len(),
        h2.stats.in_place
    );
    assert!(h2.stats.forwarded > 0);
    assert!(fixed > 80.0, "fixed-size tuples pack tightly: {fixed:.1}%");
    assert!(
        var > 70.0 && churn < var,
        "deletes leave the file emptier than it was: {churn:.1} vs {var:.1}"
    );
    let _ = rids;
}

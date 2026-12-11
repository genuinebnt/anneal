use cow_btree::crashtest;
use cow_btree::tree::*;

fn main() {
    println!("== 1. a write copies one root-to-leaf path");
    let mut db = Db::create();
    db.write(|t| (0..1000).for_each(|k| t.put(k, k)));
    let s = db.stats();
    println!("   1000 keys: height {}, {} tree pages, file {} pages", s.height, s.tree_pages, s.file_pages);
    let w0 = db.disk.writes;
    db.write(|t| t.put(500, 7));
    println!("   one update wrote {} pages (height {} path + freelist + meta)", db.disk.writes - w0, s.height);

    println!("== 2. a snapshot reader is never disturbed, and holding it costs file space");
    let mut db = Db::create();
    db.write(|t| (0..200).for_each(|k| t.put(k, 1)));
    let reader = db.begin_read();
    for r in 2..=60u64 {
        db.write(|t| (0..200).for_each(|k| t.put(k, r)));
    }
    let held = db.stats();
    println!("   reader at txid {} still sees key 77 = {:?}; the writer is at txid {} (key 77 = {:?})", reader.txid, reader.get(&db, 77), db.txid, db.get(77));
    println!("   file {} pages, {} of them on the freelist but pinned by the reader", held.file_pages, held.free_pages);
    drop(reader);
    for r in 61..=120u64 {
        db.write(|t| (0..200).for_each(|k| t.put(k, r)));
    }
    let after = db.stats();
    println!("   after the reader is dropped and 60 more commits: file {} pages (flat), {} free", after.file_pages, after.free_pages);
    assert!(after.file_pages < held.file_pages + held.file_pages / 2);
    db.check().unwrap();

    println!("== 3. crash at every point of a 12-commit workload");
    let txns: Vec<Vec<(u64, u64)>> = (1..=12u64).map(|r| (0..30).map(|i| ((i * 7 + r * 3) % 90, if (i + r) % 5 == 0 { 0 } else { r * 100 + i })).collect()).collect();
    let rep = crashtest::run(&txns, 42).unwrap();
    println!("   {} crash states, {} opened to the previous commit, {} to the one in flight, none to anything else", rep.states, rep.opened_previous, rep.opened_in_flight);
    println!("all assertions passed");
}

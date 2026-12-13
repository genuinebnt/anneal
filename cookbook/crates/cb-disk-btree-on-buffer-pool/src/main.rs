//! The demo: grow a tree far bigger than its buffer pool, show what the pool did, crash it, recover it.

use std::sync::Arc;

use disk_btree_on_buffer_pool::rng::Rng;
use disk_btree_on_buffer_pool::{BTree, MemStorage, PAGE_SIZE, Params};

fn main() {
    let disk = Arc::new(MemStorage::new());
    let tree = BTree::open(disk.clone(), 16, Params::default());
    let mut rng = Rng(2024);
    let mut keys = Vec::new();
    for i in 0..20_000u64 {
        let k = rng.below(1 << 40);
        tree.insert(k, i);
        keys.push(k);
    }
    let shape = tree.check().expect("invariants");
    let s = tree.pool_stats();
    println!("{} keys in {} pages of {PAGE_SIZE} bytes: height {}, {} leaves, {} internal", shape.entries, shape.pages, shape.height, shape.leaves, shape.internals);
    println!("pool of 16 frames: {} hits, {} misses, {} evictions, {} dirty write-backs", s.hits, s.misses, s.evictions, s.write_backs);
    println!("disk: {} page reads, {} page writes, log {} bytes", disk.page_reads(), disk.page_writes(), disk.log_len());

    let before = tree.to_vec();
    for &k in keys.iter().step_by(2) {
        tree.remove(k);
    }
    let after = tree.check().expect("invariants after deletes");
    println!("after deleting every other insert: {} keys, height {}, {} pages on the free list", after.entries, after.height, after.free_pages);

    // "Crash": drop the tree, and with it every dirty page still in the pool. The log has them.
    let want = tree.to_vec();
    drop(tree);
    let t2 = BTree::open(disk.clone(), 16, Params::default());
    assert_eq!(t2.to_vec(), want);
    t2.check().expect("invariants after recovery");
    println!("recovered after losing the pool: {} keys identical (was {} before the deletes)", want.len(), before.len());
    println!("all assertions passed");
}

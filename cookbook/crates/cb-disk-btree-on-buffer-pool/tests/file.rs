//! The same tree on real files: dropping it without a checkpoint loses the dirty pool pages, and the log brings them back.

use std::sync::Arc;

use disk_btree_on_buffer_pool::{BTree, FileStorage, Params};

#[test]
fn a_tree_on_disk_survives_losing_its_buffer_pool() {
    let dir = std::env::temp_dir().join(format!("anneal_btree_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    {
        let t = BTree::open(Arc::new(FileStorage::open(&dir).unwrap()), 8, Params::default());
        for k in 0..3000u64 {
            t.insert(k * 7 % 3001, k);
        }
        t.checkpoint();
        for k in 0..500u64 {
            t.remove(k * 7 % 3001);
        }
        // dropped here with unflushed pages: a process crash
    }
    let t = BTree::open(Arc::new(FileStorage::open(&dir).unwrap()), 8, Params::default());
    let shape = t.check().unwrap();
    assert_eq!(shape.entries, 3000 - 500);
    assert_eq!(t.get(7), None);
    assert_eq!(t.get(7 * 500 % 3001), Some(500));
    assert!(shape.height >= 3);
    let _ = std::fs::remove_dir_all(&dir);
}

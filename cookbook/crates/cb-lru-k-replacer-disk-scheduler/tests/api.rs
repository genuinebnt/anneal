//! The public API, used the way a reader would use it: a disk, a pool over it, guards, and the replacer alone.

use lru_k_replacer_disk_scheduler::{
    BufferPool, Disk, LruKReplacer, WORDS, check_page, make_page, set_word, word,
};

#[test]
fn write_through_a_guard_evict_and_read_it_back() {
    let disk = Disk::with_pages(8);
    let pool = BufferPool::new(2, 2, disk.clone(), 8);
    {
        let mut g = pool.fetch_write(4).unwrap();
        *g = make_page(4, 9);
    }
    for p in 0..3 {
        drop(pool.fetch_read(p).unwrap()); // push page 4 out
    }
    assert_eq!(
        check_page(&disk.read(4), 4),
        9,
        "the dirty victim was written back"
    );
    assert_eq!(check_page(&pool.fetch_read(4).unwrap(), 4), 9);
}

#[test]
fn a_new_page_gets_the_next_id_and_can_be_deleted() {
    let pool = BufferPool::new(2, 2, Disk::with_pages(8), 100);
    let (id, mut g) = pool.new_page().unwrap();
    assert_eq!(id, 100);
    (0..WORDS).for_each(|i| set_word(&mut g, i, 1));
    assert_eq!(word(&g, 3), 1);
    assert!(!pool.delete_page(id), "pinned by the guard");
    drop(g);
    assert!(pool.delete_page(id));
    pool.flush_all();
    assert_eq!(pool.dirty_count(), 0);
}

#[test]
fn the_replacer_alone() {
    let mut r = LruKReplacer::new(2);
    for f in [0, 1, 0] {
        r.record_access(f);
        r.set_evictable(f, true);
    }
    assert_eq!(r.evict(), Some(1), "frame 1 has one access: +inf distance");
}

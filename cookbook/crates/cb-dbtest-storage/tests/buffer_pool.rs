//! Shape 5: the cache. A model test of what the pool must return, then threads for what it must never do.
use dbtest_kit::Rng;
use lru_k_replacer_disk_scheduler::{BufferPool, Disk, check_page, make_page, set_word, WORDS};
use std::collections::HashMap;
use std::sync::Arc;

#[test]
fn pool_reads_back_the_last_write_across_evictions() {
    // 40 pages through 5 frames: nearly every access evicts. The model is a plain map of page -> version.
    for seed in 0..20u64 {
        let disk = Disk::with_pages(40);
        for id in 0..40 {
            disk.write(id, &make_page(id, 1));
        }
        let pool = BufferPool::new(5, 2, disk, 40);
        let mut model: HashMap<u64, u64> = (0..40).map(|i| (i, 1)).collect();
        let mut r = Rng::new(seed);
        for step in 0..2000 {
            let id = r.skewed(40);
            if r.chance(40) {
                let mut g = pool.fetch_write(id).expect("no page is pinned, so a frame must be available");
                let v = check_page(&g, id) + 1;
                for w in 1..WORDS {
                    set_word(&mut g, w, v);
                }
                model.insert(id, v);
            } else {
                let g = pool.fetch_read(id).unwrap();
                assert_eq!(check_page(&g, id), model[&id], "seed {seed} step {step}: stale or foreign page {id}");
            }
            if step % 300 == 0 {
                pool.flush_all();
                assert_eq!(pool.dirty_count(), 0, "flush_all left dirty frames");
            }
        }
    }
}

#[test]
fn when_every_frame_is_pinned_a_fetch_fails_instead_of_stealing() {
    let disk = Disk::with_pages(10);
    (0..10).for_each(|id| disk.write(id, &make_page(id, 1)));
    let pool = BufferPool::new(3, 2, disk, 10);
    let a = pool.fetch_read(0).unwrap();
    let b = pool.fetch_read(1).unwrap();
    let c = pool.fetch_read(2).unwrap();
    assert!(pool.fetch_read(3).is_none(), "a fourth page must not displace a pinned one");
    assert_eq!((check_page(&a, 0), check_page(&b, 1), check_page(&c, 2)), (1, 1, 1));
    drop(c);
    assert!(pool.fetch_read(3).is_some(), "an unpinned frame must become evictable");
}

#[test]
fn threads_never_see_a_foreign_or_torn_page() {
    // Invariant under concurrency: whatever else happens, a pinned page is the page asked for and is not torn.
    // Writers bump a version; each page's version must never go down as seen by anyone.
    let disk = Disk::with_pages(30);
    (0..30).for_each(|id| disk.write(id, &make_page(id, 1)));
    let pool = Arc::new(BufferPool::new(6, 2, disk, 30));
    let handles: Vec<_> = (0..4u64)
        .map(|t| {
            let pool = pool.clone();
            std::thread::spawn(move || {
                let mut r = Rng::new(100 + t);
                let mut last_seen = [0u64; 30];
                for _ in 0..3000 {
                    let id = r.skewed(30);
                    if r.chance(30) {
                        if let Some(mut g) = pool.fetch_write(id) {
                            let v = check_page(&g, id) + 1;
                            for w in 1..WORDS {
                                set_word(&mut g, w, v);
                            }
                            last_seen[id as usize] = last_seen[id as usize].max(v);
                        }
                    } else if let Some(g) = pool.fetch_read(id) {
                        let v = check_page(&g, id);
                        assert!(v >= last_seen[id as usize], "page {id} went back in time: {v} < {}", last_seen[id as usize]);
                        last_seen[id as usize] = v;
                    } // None is legal: six frames, four threads, all pinned
                }
            })
        })
        .collect();
    handles.into_iter().for_each(|h| h.join().unwrap());
}

#[test]
fn a_pinned_page_cannot_be_deleted() {
    let disk = Disk::with_pages(4);
    (0..4).for_each(|id| disk.write(id, &make_page(id, 1)));
    let pool = BufferPool::new(2, 2, disk, 4);
    let g = pool.fetch_read(1).unwrap();
    assert!(!pool.delete_page(1), "deleting a pinned page would free a frame someone is reading");
    drop(g);
    assert!(pool.delete_page(1));
}

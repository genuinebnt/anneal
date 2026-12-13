//! The public API, used the way a reader would use it: one tree shared by scoped threads, one context per thread.

use bw_tree_latch_free::{BwTree, Ctx};

#[test]
fn threads_share_the_tree_by_reference() {
    let mut t = BwTree::new();
    std::thread::scope(|s| {
        for tid in 0..4u64 {
            let t = &t;
            s.spawn(move || {
                let mut ctx = Ctx::new(tid as usize);
                for k in 0..500 {
                    assert_eq!(t.upsert(&mut ctx, k * 4 + tid, k), None);
                }
                t.drain(&mut ctx);
            });
        }
    });
    let mut ctx = Ctx::new(0);
    let (all, _pages) = t.scan_all(&mut ctx);
    assert_eq!(all.len(), 2000);
    assert_eq!(t.get(&mut ctx, 4 * 17 + 3), Some(17));
    t.drain(&mut ctx);
    let (allocated, freed) = t.shutdown();
    assert_eq!(allocated, freed, "every record freed exactly once");
}

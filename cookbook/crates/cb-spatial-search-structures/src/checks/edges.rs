//! Empty indexes, zero results asked for, and arguments at the limits.

use std::sync::Mutex;

use crate::bktree::BkTree;
use crate::grid::Grid;
use crate::kdtree::KdTree;
use crate::quadtree::Quadtree;
use crate::rng::Rng;
use crate::rtree::{RTree, Rect};
use crate::vptree::VpTree;

/// Held for the whole swap of the panic hook. The hook is global to the process and tests run in parallel: without
/// the lock, two swaps could interleave and one would restore the other's silent hook for good.
static HOOK_LOCK: Mutex<()> = Mutex::new(());

/// True if `f` panics (its message is not printed).
fn panics(f: impl FnOnce()) -> bool {
    let _swap = HOOK_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let old = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    std::panic::set_hook(old);
    r.is_err()
}

/// Empty indexes, zero results asked for, and arguments at the limits.
pub fn edge_cases() {
    let pts = [0.1, 0.2, 0.3, 0.4];
    assert!(KdTree::build(&pts, 2).knn(&[0.0, 0.0], 0).0.is_empty());
    let apart = |a: usize, b: usize| a.abs_diff(b) as f64;
    let vp = VpTree::build(vec![0, 1, 2], &apart, &mut Rng::new(1));
    assert!(vp.knn(&|i| i as f64, 0).0.is_empty());

    assert!(panics(|| drop(Quadtree::new(&[(0.5, 0.5), (2.0, 0.5)]))));
    assert_eq!(
        Quadtree::new(&[(1.0, 1.0)]).range(0.9, 0.9, 1.0, 1.0).0,
        [0]
    );

    let mut bk = BkTree::new();
    assert!(bk.query("a", 1).0.is_empty());
    bk.insert("a");
    bk.insert("bc");
    assert_eq!(bk.query("zz", usize::MAX).0.len(), 2);

    let corner = [(0.0, 0.0)];
    let grid = Grid::new(&corner, 0.01);
    assert!(grid.within((1e300, -1e300), 0.01).is_empty());

    assert!(panics(|| drop(RTree::bulk_load(vec![], 1))), "fan-out 1");
    // the time limit only turns an endless loop into a failure
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let everywhere = Rect {
            x0: -1e9,
            y0: -1e9,
            x1: 1e9,
            y1: 1e9,
        };
        tx.send(RTree::bulk_load(vec![], 16).window(&everywhere).0)
    });
    assert_eq!(
        rx.recv_timeout(std::time::Duration::from_secs(20)),
        Ok(vec![]),
        "loading no rectangles must end"
    );
}

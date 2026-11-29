//! The checks of Q21 to Q24: each `qN()` compares the answers in `rust_ownership.rs` with an oracle,
//! on hand-written cases and on seeded random trees.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use super::search_trees::lca_oracle;
use crate::corpus::random::{Rng, rt, unique_tree};
use crate::corpus::tree::{T, clone_tree, ino, levels, node, pre, t};
use crate::rust_ownership::{
    add_all, find_p, from_rc, inorder_rc, insert_iter, invert_rc, lca_parent, lca_rc, leftmost,
    max_depth_rc, sum_tree, to_parented, to_rc,
};
use crate::search_trees::{bst_contains, bst_insert, lca};
use crate::traversals::{inorder_iter, invert, invert_iter, level_order, max_depth, preorder_iter};

// Q21: the answers are in rust_ownership.rs, under the Q21 banner.
pub fn q21() {
    let mut r = Rng(0x1015);
    for _ in 0..2000 {
        let n = r.range(15);
        let mut tr = rt(&mut r, n, -50, 50);
        let vals = pre(&tr);
        assert_eq!(sum_tree(&tr), vals.iter().map(|&x| x as i64).sum::<i64>());
        add_all(&mut tr, 7);
        assert_eq!(pre(&tr), vals.iter().map(|x| x + 7).collect::<Vec<_>>());
        assert_eq!(leftmost(&tr).copied(), {
            let mut c = tr.as_deref();
            let mut last = None;
            while let Some(x) = c {
                last = Some(x.val);
                c = x.left.as_deref();
            }
            last
        });
    }
    let (mut a, mut b): (T, T) = (None, None);
    let mut r = Rng(0x1016);
    for _ in 0..500 {
        let v = r.int(-1000, 1000);
        insert_iter(&mut a, v);
        let mut c = b.take();
        // recursive insert variant ignores duplicates; insert_iter puts them right. Compare after normalising on unique values.
        if !bst_contains(&c, v) {
            bst_insert(&mut c, v);
        }
        b = c;
    }
    let mut ua = ino(&a);
    ua.dedup();
    assert_eq!(ua, ino(&b));
}

// Q22: the answers are in rust_ownership.rs, under the Q22 banner.
pub fn q22() {
    let mut r = Rng(0x1017);
    for _ in 0..2000 {
        let n = r.range(14);
        let tr = unique_tree(&mut r, n);
        let rc = to_rc(&tr);
        assert_eq!(max_depth_rc(&rc), max_depth(&tr));
        assert_eq!(inorder_rc(&rc), ino(&tr));
        if n > 0 {
            let vals = pre(&tr);
            let (p, q) = (vals[r.range(n)], vals[r.range(n)]);
            assert_eq!(
                lca_rc(&rc, p, q).map(|x| x.borrow().val),
                lca(tr.as_deref(), p, q).map(|x| x.val)
            );
        }
        invert_rc(&rc);
        let mut b = clone_tree(&tr);
        invert(&mut b);
        assert_eq!(levels(&from_rc(&rc)), levels(&b));
    }
    // Rc::clone shares the node, a deep copy does not
    let root = to_rc(&t(&[1, 2, 3]));
    let shared = root.clone();
    assert_eq!(Rc::strong_count(root.as_ref().unwrap()), 2);
    shared.as_ref().unwrap().borrow_mut().val = 99;
    assert_eq!(
        root.as_ref().unwrap().borrow().val,
        99,
        "same node: change is visible through both handles"
    );
    let deep = to_rc(&from_rc(&root));
    deep.as_ref().unwrap().borrow_mut().val = -1;
    assert_eq!(
        root.as_ref().unwrap().borrow().val,
        99,
        "deep copy is independent"
    );
    assert_eq!(Rc::strong_count(deep.as_ref().unwrap()), 1);
    // RefCell enforces the borrow rules at RUNTIME
    let cell = Rc::new(RefCell::new(5));
    {
        let _g1 = cell.borrow_mut();
        assert!(
            cell.try_borrow_mut().is_err() && cell.try_borrow().is_err(),
            "second borrow_mut is refused"
        );
    }
    assert!(cell.try_borrow_mut().is_ok());
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {})); // keep the expected panic message out of the output
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _a = cell.borrow_mut();
        let _b = cell.borrow_mut(); // panics: already borrowed
    }));
    std::panic::set_hook(hook);
    assert!(
        caught.is_err(),
        "a double borrow_mut panics instead of compiling or silently aliasing"
    );
}

// Q23: the answers are in rust_ownership.rs, under the Q23 banner.
pub fn q23() {
    let mut r = Rng(0x1018);
    for _ in 0..2000 {
        let n = 1 + r.range(14);
        let tr = unique_tree(&mut r, n);
        let root = to_parented(&tr, &Weak::new()).unwrap();
        let vals = pre(&tr);
        let (p, q) = (vals[r.range(n)], vals[r.range(n)]);
        let (a, b) = (find_p(&root, p).unwrap(), find_p(&root, q).unwrap());
        assert_eq!(Some(lca_parent(&a, &b).val), lca_oracle(&tr, p, q));
    }
    // no cycle: children point UP weakly, so dropping the root really frees everything
    let tr = t(&[1, 2, 3]);
    let root = to_parented(&tr, &Weak::new()).unwrap();
    let child = root.left.borrow().clone().unwrap();
    assert_eq!(
        Rc::strong_count(&root),
        1,
        "children hold only Weak references to the root"
    );
    assert_eq!(Rc::weak_count(&root), 2);
    assert_eq!(child.parent.borrow().upgrade().map(|p| p.val), Some(1));
    drop(root);
    assert!(
        child.parent.borrow().upgrade().is_none(),
        "parent is gone, Weak::upgrade returns None (no leak, no dangling pointer)"
    );
}

// Q24: the answers are in rust_ownership.rs, under the Q24 banner.
pub fn q24() {
    let h = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| {
            let mut tr: T = None;
            for i in 0..100_000 {
                tr = node(i, tr, None);
            }
            let depth = level_order(&tr).len();
            let first = inorder_iter(&tr)[0];
            let sum: i64 = preorder_iter(&tr).iter().map(|&x| x as i64).sum();
            invert_iter(&mut tr); // spine now leans right
            let after = inorder_iter(&tr);
            drop(tr); // iterative Drop: no overflow
            (depth, first, sum, after.len())
        })
        .unwrap();
    let (depth, first, sum, n) = h
        .join()
        .expect("iterative code must survive a 100k-deep tree");
    assert_eq!((depth, first, n), (100_000, 0, 100_000));
    assert_eq!(sum, (0..100_000i64).sum::<i64>());
}

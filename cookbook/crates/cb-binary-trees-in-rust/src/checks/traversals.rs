//! The checks of Q1 to Q4: each `qN()` compares the answers in `traversals.rs` with an oracle,
//! on hand-written cases and on seeded random trees.

use crate::corpus::random::{Rng, rt};
use crate::corpus::tree::{
    N, T, clone_tree, ino, levels, lv, post, pre, root_leaf_paths, t, to_arena,
};
use crate::traversals::{
    inorder_iter, invert, invert_iter, level_order, max_depth, min_depth, min_depth_bfs, morris,
    postorder_iter, preorder_iter, right_view, zigzag,
};

// Q1: the answers are in traversals.rs, under the Q1 banner.
pub fn q1() {
    let x = t(&[1, N, 2, 3]);
    assert_eq!(
        (ino(&x), pre(&x), post(&x)),
        (vec![1, 3, 2], vec![1, 2, 3], vec![3, 2, 1])
    );
    assert!(inorder_iter(&None).is_empty() && morris(&to_arena(&None), true).is_empty());
    let mut r = Rng(0x1001);
    for _ in 0..2000 {
        let n = r.range(15);
        let tr = rt(&mut r, n, -9, 9);
        let a = to_arena(&tr);
        assert_eq!(inorder_iter(&tr), ino(&tr));
        assert_eq!(preorder_iter(&tr), pre(&tr));
        assert_eq!(postorder_iter(&tr), post(&tr));
        assert_eq!(morris(&a, true), ino(&tr));
        assert_eq!(morris(&a, false), pre(&tr));
    }
}

fn levels_dfs(t: &T, d: usize, out: &mut Vec<Vec<i32>>) {
    if let Some(n) = t {
        if out.len() == d {
            out.push(vec![]);
        }
        out[d].push(n.val);
        levels_dfs(&n.left, d + 1, out);
        levels_dfs(&n.right, d + 1, out);
    }
}

// Q2: the answers are in traversals.rs, under the Q2 banner.
pub fn q2() {
    let x = t(&[3, 9, 20, N, N, 15, 7]);
    assert_eq!(level_order(&x), vec![vec![3], vec![9, 20], vec![15, 7]]);
    assert_eq!(zigzag(&x), vec![vec![3], vec![20, 9], vec![15, 7]]);
    assert_eq!(right_view(&x), vec![3, 20, 7]);
    assert!(level_order(&None).is_empty());
    let mut r = Rng(0x1002);
    for _ in 0..2000 {
        let n = r.range(16);
        let tr = rt(&mut r, n, -9, 9);
        let mut o = vec![];
        levels_dfs(&tr, 0, &mut o);
        assert_eq!(level_order(&tr), o);
        let mut z = o.clone();
        for i in (1..z.len()).step_by(2) {
            z[i].reverse();
        }
        assert_eq!(zigzag(&tr), z);
        assert_eq!(
            right_view(&tr),
            o.iter().map(|l| l[l.len() - 1]).collect::<Vec<_>>()
        );
    }
}

// Q3: the answers are in traversals.rs, under the Q3 banner.
pub fn q3() {
    let x = t(&[3, 9, 20, N, N, 15, 7]);
    assert_eq!((max_depth(&x), min_depth(&x)), (3, 2));
    assert_eq!(min_depth(&t(&[1, 2])), 2, "one-child root is not a leaf");
    let mut r = Rng(0x1003);
    for _ in 0..2000 {
        let n = r.range(16);
        let tr = rt(&mut r, n, -9, 9);
        let paths = root_leaf_paths(&tr);
        assert_eq!(
            max_depth(&tr),
            paths.iter().map(|p| p.len()).max().unwrap_or(0)
        );
        assert_eq!(
            min_depth(&tr),
            paths.iter().map(|p| p.len()).min().unwrap_or(0)
        );
        assert_eq!(min_depth_bfs(&tr), min_depth(&tr));
    }
}

fn mirror_pre(t: &T, o: &mut Vec<i32>) {
    if let Some(n) = t {
        o.push(n.val);
        mirror_pre(&n.right, o);
        mirror_pre(&n.left, o);
    }
}

// Q4: the answers are in traversals.rs, under the Q4 banner.
pub fn q4() {
    let mut x = t(&[4, 2, 7, 1, 3, 6, 9]);
    invert(&mut x);
    assert_eq!(levels(&x), lv(&[4, 7, 2, 9, 6, 3, 1]));
    let mut e: T = None;
    invert(&mut e);
    invert_iter(&mut e);
    let mut r = Rng(0x1004);
    for _ in 0..2000 {
        let n = r.range(16);
        let tr = rt(&mut r, n, -9, 9);
        let (mut a, mut b) = (clone_tree(&tr), clone_tree(&tr));
        invert(&mut a);
        invert_iter(&mut b);
        let mut m = vec![];
        mirror_pre(&tr, &mut m);
        assert_eq!(pre(&a), m);
        assert_eq!(levels(&a), levels(&b));
        invert(&mut a);
        assert_eq!(levels(&a), levels(&tr), "inverting twice is the identity");
    }
}

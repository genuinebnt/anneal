//! The checks of Q9 to Q12: each `qN()` compares the answers in `search_trees.rs` with an oracle,
//! on hand-written cases and on seeded random trees.

use std::collections::BTreeSet;

use super::{bst_from, rand_bst};
use crate::corpus::random::{Rng, rand_tree, set_nth, unique_tree};
use crate::corpus::tree::{N, T, ino, leaf, node, pre, size, t};
use crate::search_trees::{
    bst_contains, bst_delete, bst_insert, is_bst, is_bst_inorder, is_bst_parent_only, kth_smallest,
    lca, lca_bst,
};

fn is_bst_oracle(t: &T) -> bool {
    match t {
        None => true,
        Some(n) => {
            ino(&n.left).iter().all(|&x| x < n.val)
                && ino(&n.right).iter().all(|&x| x > n.val)
                && is_bst_oracle(&n.left)
                && is_bst_oracle(&n.right)
        }
    }
}

// Q9: the answers are in search_trees.rs, under the Q9 banner.
pub fn q9() {
    assert!(!is_bst(&t(&[5, 1, 4, N, N, 3, 6])) && is_bst(&t(&[2, 1, 3])) && is_bst(&None));
    let tricky = t(&[5, 4, 6, N, N, 3, 7]);
    assert!(
        is_bst_parent_only(&tricky) && !is_bst(&tricky),
        "parent-only check is wrong"
    );
    assert!(
        is_bst(&node(0, leaf(i32::MIN), leaf(i32::MAX)))
            && is_bst(&node(i32::MIN, None, leaf(i32::MAX)))
    );
    assert!(!is_bst(&node(5, leaf(5), None)), "duplicates are invalid");
    let (mut yes, mut no) = (0, 0);
    let mut r = Rng(0x1009);
    for _ in 0..2000 {
        let mut tr = match r.range(3) {
            0 => rand_tree(&mut r, 8, 0, 6, false),
            _ => rand_bst(&mut r, 10),
        };
        if r.range(2) == 0 && size(&tr) > 0 {
            let mut k = r.range(size(&tr));
            set_nth(&mut tr, &mut k, r.int(-20, 20));
        }
        let want = is_bst_oracle(&tr);
        assert_eq!(is_bst(&tr), want);
        assert_eq!(is_bst_inorder(&tr), want);
        if want { yes += 1 } else { no += 1 }
    }
    assert!(yes > 100 && no > 100);
}

// Q10: the answers are in search_trees.rs, under the Q10 banner.
pub fn q10() {
    assert_eq!(kth_smallest(&t(&[3, 1, 4, N, 2]), 1), Some(1));
    assert_eq!(kth_smallest(&t(&[5, 3, 6, 2, 4, N, N, 1]), 3), Some(3));
    let mut r = Rng(0x100A);
    for _ in 0..2000 {
        let tr = rand_bst(&mut r, 15);
        let s = ino(&tr);
        for k in 1..=s.len() {
            assert_eq!(kth_smallest(&tr, k), Some(s[k - 1]));
        }
        assert_eq!(kth_smallest(&tr, s.len() + 1), None);
    }
}

fn path_to(t: &T, v: i32) -> Option<Vec<i32>> {
    let n = t.as_ref()?;
    if n.val == v {
        return Some(vec![v]);
    }
    let mut p = path_to(&n.left, v).or_else(|| path_to(&n.right, v))?;
    p.insert(0, n.val);
    Some(p)
}

pub(crate) fn lca_oracle(t: &T, p: i32, q: i32) -> Option<i32> {
    let (a, b) = (path_to(t, p)?, path_to(t, q)?);
    a.iter()
        .zip(&b)
        .take_while(|(x, y)| x == y)
        .last()
        .map(|(x, _)| *x)
}

// Q11: the answers are in search_trees.rs, under the Q11 banner.
pub fn q11() {
    let x = t(&[3, 5, 1, 6, 2, 0, 8, N, N, 7, 4]);
    assert_eq!(lca(x.as_deref(), 5, 1).map(|n| n.val), Some(3));
    assert_eq!(lca(x.as_deref(), 5, 4).map(|n| n.val), Some(5));
    let mut r = Rng(0x100B);
    for _ in 0..2000 {
        let n = 1 + r.range(14);
        let tr = unique_tree(&mut r, n);
        let vals = pre(&tr);
        let (p, q) = (vals[r.range(n)], vals[r.range(n)]);
        assert_eq!(
            lca(tr.as_deref(), p, q).map(|x| x.val),
            lca_oracle(&tr, p, q)
        );
        let b = bst_from(&{
            let mut v: Vec<i32> = (0..n as i32).map(|x| x * 2 - 7).collect();
            for i in (1..v.len()).rev() {
                v.swap(i, r.range(i + 1));
            }
            v
        });
        let bv = pre(&b);
        let (p, q) = (bv[r.range(n)], bv[r.range(n)]);
        assert_eq!(lca_bst(&b, p, q), lca_oracle(&b, p, q));
        assert_eq!(lca_bst(&b, p, q), lca(b.as_deref(), p, q).map(|x| x.val));
    }
}

// Q12: the answers are in search_trees.rs, under the Q12 banner.
pub fn q12() {
    let mut x = t(&[5, 3, 6, 2, 4, N, 7]);
    assert!(bst_delete(&mut x, 3));
    assert_eq!(ino(&x), vec![2, 4, 5, 6, 7]);
    assert!(bst_delete(&mut x, 5) && is_bst(&x) && !bst_delete(&mut x, 99));
    let mut e: T = None;
    assert!(!bst_delete(&mut e, 1));
    let mut model = BTreeSet::new();
    let mut tr: T = None;
    let mut r = Rng(0x100C);
    for _ in 0..6000 {
        let v = r.int(-15, 15);
        match r.range(3) {
            0 => assert_eq!(bst_insert(&mut tr, v), model.insert(v)),
            1 => assert_eq!(bst_delete(&mut tr, v), model.remove(&v)),
            _ => assert_eq!(bst_contains(&tr, v), model.contains(&v)),
        }
        assert!(is_bst(&tr));
        assert_eq!(ino(&tr), model.iter().copied().collect::<Vec<_>>());
    }
}

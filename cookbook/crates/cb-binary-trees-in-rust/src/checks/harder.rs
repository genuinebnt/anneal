//! The checks of Q18 to Q20: each `qN()` compares the answers in `harder.rs` with an oracle,
//! on hand-written cases and on seeded random trees.

use super::bst_from;
use crate::corpus::random::{Rng, rt};
use crate::corpus::tree::{N, T, clone_tree, ino, levels, lv, t, to_arena};
use crate::harder::{recover_tree, swap_vals, tree_to_dll, vertical_order};
use crate::search_trees::is_bst;

// Q18: the answers are in harder.rs, under the Q18 banner.
pub fn q18() {
    assert!(tree_to_dll(&mut to_arena(&None)).is_none());
    let mut r = Rng(0x1012);
    for _ in 0..2000 {
        let n = r.range(16);
        let tr = rt(&mut r, n, -9, 9);
        let want = ino(&tr);
        let mut a = to_arena(&tr);
        let head = tree_to_dll(&mut a);
        let mut fwd = vec![];
        if let Some(h) = head {
            let mut c = h;
            loop {
                fwd.push(a.val[c]);
                c = a.right[c].unwrap();
                if c == h {
                    break;
                }
            }
            let tail = a.left[h].unwrap();
            let mut back = vec![];
            let mut c = tail;
            loop {
                back.push(a.val[c]);
                c = a.left[c].unwrap();
                if c == tail {
                    break;
                }
            }
            back.reverse();
            assert_eq!(back, want);
        }
        assert_eq!(fwd, want);
    }
}

fn vertical_oracle(t: &T) -> Vec<Vec<i32>> {
    fn go(t: &T, c: i32, r: usize, out: &mut Vec<(i32, usize, i32)>) {
        if let Some(n) = t {
            out.push((c, r, n.val));
            go(&n.left, c - 1, r + 1, out);
            go(&n.right, c + 1, r + 1, out);
        }
    }
    let mut all = vec![];
    go(t, 0, 0, &mut all);
    all.sort();
    let mut res: Vec<Vec<i32>> = vec![];
    let mut last = None;
    for (c, _, v) in all {
        if last == Some(c) {
            res.last_mut().unwrap().push(v);
        } else {
            res.push(vec![v]);
            last = Some(c);
        }
    }
    res
}

// Q19: the answers are in harder.rs, under the Q19 banner.
pub fn q19() {
    assert_eq!(
        vertical_order(&t(&[3, 9, 20, N, N, 15, 7])),
        vec![vec![9], vec![3, 15], vec![20], vec![7]]
    );
    assert!(vertical_order(&None).is_empty());
    let mut r = Rng(0x1013);
    for _ in 0..2000 {
        let n = r.range(18);
        let tr = rt(&mut r, n, -3, 3);
        assert_eq!(vertical_order(&tr), vertical_oracle(&tr));
    }
}

// Q20: the answers are in harder.rs, under the Q20 banner.
pub fn q20() {
    let mut x = t(&[1, 3, N, N, 2]);
    recover_tree(&mut x);
    assert_eq!(levels(&x), lv(&[3, 1, N, N, 2]));
    let mut adj = t(&[2, 3, 1]);
    recover_tree(&mut adj);
    assert!(is_bst(&adj));
    let mut r = Rng(0x1014);
    for _ in 0..2000 {
        let mut vals: Vec<i32> = (0..2 + r.range(14) as i32).map(|x| x * 2 - 9).collect();
        for i in (1..vals.len()).rev() {
            vals.swap(i, r.range(i + 1));
        }
        let good = bst_from(&vals);
        let sorted = ino(&good);
        let (a, b) = {
            let i = r.range(sorted.len());
            let mut j = r.range(sorted.len());
            if j == i {
                j = (j + 1) % sorted.len();
            }
            (sorted[i], sorted[j])
        };
        let mut bad = clone_tree(&good);
        swap_vals(&mut bad, a, b);
        assert!(!is_bst(&bad));
        recover_tree(&mut bad);
        assert_eq!(levels(&bad), levels(&good));
    }
}

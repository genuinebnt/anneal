//! The checks of Q13 to Q17: each `qN()` compares the answers in `serialize_and_rebuild.rs` with an oracle,
//! on hand-written cases and on seeded random trees.

use crate::corpus::random::{Rng, rt, unique_tree};
use crate::corpus::tree::{N, from_levels, height, ino, levels, lv, post, pre, t};
use crate::paths_and_shapes::is_balanced;
use crate::search_trees::is_bst;
use crate::serialize_and_rebuild::{
    build_pre_in, count_complete, deserialize, flatten_tree, serialize, sorted_iter_to_bst,
    sorted_to_bst,
};

// Q13: the answers are in serialize_and_rebuild.rs, under the Q13 banner.
pub fn q13() {
    assert_eq!(
        serialize(&t(&[1, 2, 3, N, N, 4, 5])),
        "1,2,#,#,3,4,#,#,5,#,#"
    );
    assert!(deserialize("#").is_none());
    let mut r = Rng(0x100D);
    for _ in 0..2000 {
        let n = r.range(16);
        let tr = rt(&mut r, n, -50, 50);
        assert_eq!(levels(&deserialize(&serialize(&tr))), levels(&tr));
        assert_eq!(
            levels(&from_levels(&levels(&tr))),
            levels(&tr),
            "level-order format round-trips too"
        );
    }
}

// Q14: the answers are in serialize_and_rebuild.rs, under the Q14 banner.
pub fn q14() {
    let x = build_pre_in(&[3, 9, 20, 15, 7], &[9, 3, 15, 20, 7]);
    assert_eq!(levels(&x), lv(&[3, 9, 20, N, N, 15, 7]));
    assert!(build_pre_in(&[], &[]).is_none());
    let mut r = Rng(0x100E);
    for _ in 0..2000 {
        let n = r.range(20);
        let tr = unique_tree(&mut r, n);
        let rebuilt = build_pre_in(&pre(&tr), &ino(&tr));
        assert_eq!(levels(&rebuilt), levels(&tr));
        assert_eq!(post(&rebuilt), post(&tr));
    }
}

// Q15: the answers are in serialize_and_rebuild.rs, under the Q15 banner.
pub fn q15() {
    assert_eq!(
        levels(&sorted_to_bst(&[-10, -3, 0, 5, 9])),
        lv(&[0, -3, 9, -10, N, 5])
    );
    assert!(sorted_to_bst(&[]).is_none());
    let mut r = Rng(0x100F);
    for _ in 0..2000 {
        let n = r.range(40);
        let mut v: Vec<i32> = (0..n).map(|_| r.int(-100, 100)).collect();
        v.sort();
        v.dedup();
        for tr in [
            sorted_to_bst(&v),
            sorted_iter_to_bst(&mut v.iter().copied(), v.len()),
        ] {
            assert_eq!(ino(&tr), v);
            assert!(is_bst(&tr) && is_balanced(&tr));
            let min_h = (usize::BITS - v.len().leading_zeros()) as usize; // ceil(log2(n+1))
            assert_eq!(
                height(&tr),
                min_h,
                "a balanced BST of n nodes has the minimum possible height"
            );
        }
    }
}

// Q16: the answers are in serialize_and_rebuild.rs, under the Q16 banner.
pub fn q16() {
    let x = flatten_tree(t(&[1, 2, 5, 3, 4, N, 6]));
    assert_eq!(pre(&x), vec![1, 2, 3, 4, 5, 6]);
    let mut r = Rng(0x1010);
    for _ in 0..2000 {
        let n = r.range(20);
        let tr = rt(&mut r, n, -9, 9);
        let before = pre(&tr);
        let f = flatten_tree(tr);
        let (mut chain, mut cur) = (vec![], f.as_deref());
        while let Some(n) = cur {
            assert!(n.left.is_none(), "all left pointers must be null");
            chain.push(n.val);
            cur = n.right.as_deref();
        }
        assert_eq!(chain, before);
    }
}

// Q17: the answers are in serialize_and_rebuild.rs, under the Q17 banner.
pub fn q17() {
    for n in 0..=600usize {
        let lvls: Vec<Option<i32>> = (0..n as i32).map(Some).collect(); // level order with no gaps is a complete tree
        let tr = from_levels(&lvls);
        let mut steps = 0;
        assert_eq!(count_complete(&tr, &mut steps), n);
        let lg = (usize::BITS - n.leading_zeros()) as usize + 1;
        assert!(
            steps <= 2 * lg * lg,
            "n={n} steps={steps}: must be O(log^2 n)"
        );
    }
}

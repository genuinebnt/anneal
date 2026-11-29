//! The checks of Q5 to Q8: each `qN()` compares the answers in `paths_and_shapes.rs` with an oracle,
//! on hand-written cases and on seeded random trees.

use crate::corpus::random::{Rng, rand_tree, rt};
use crate::corpus::tree::{
    N, T, clone_tree, height, levels, node, path_nodes, root_leaf_paths, t, to_arena,
};
use crate::paths_and_shapes::{
    diameter, has_path_sum, is_balanced, is_subtree, is_symmetric, max_path_sum, path_sum_all,
    same_tree,
};
use crate::traversals::invert;

fn ser(t: &T) -> String {
    match t {
        None => ",#".to_string(),
        Some(n) => format!(",{}{}{}", n.val, ser(&n.left), ser(&n.right)),
    }
}

// Q5: the answers are in paths_and_shapes.rs, under the Q5 banner.
pub fn q5() {
    assert!(same_tree(&t(&[1, 2, 3]), &t(&[1, 2, 3])) && !same_tree(&t(&[1, 2]), &t(&[1, N, 2])));
    assert!(is_symmetric(&t(&[1, 2, 2, 3, 4, 4, 3])) && !is_symmetric(&t(&[1, 2, 2, N, 3, N, 3])));
    assert!(
        is_subtree(&t(&[3, 4, 5, 1, 2]), &t(&[4, 1, 2]))
            && !is_subtree(&t(&[3, 4, 5, 1, 2, N, N, N, N, 0]), &t(&[4, 1, 2]))
    );
    let mut r = Rng(0x1005);
    let (mut sym_true, mut sub_true) = (0, 0);
    for _ in 0..2000 {
        let n = r.range(8);
        let a = rt(&mut r, n, 0, 2);
        let b = if r.range(2) == 0 {
            clone_tree(&a)
        } else {
            rand_tree(&mut r, n, 0, 2, true)
        };
        assert_eq!(same_tree(&a, &b), levels(&a) == levels(&b));
        // symmetric: half the time build one by mirroring
        let s = if r.range(2) == 0 {
            let half = rand_tree(&mut r, n, 0, 2, true);
            let mut m = clone_tree(&half);
            invert(&mut m);
            node(1, half, m)
        } else {
            a
        };
        let mut mir = clone_tree(&s);
        invert(&mut mir);
        let want = levels(&s) == levels(&mir);
        sym_true += want as usize;
        assert_eq!(is_symmetric(&s), want);
        // subtree: take a random subtree of s (or a random tree) and compare with the serialisation oracle
        let cand = if r.range(2) == 0 {
            b
        } else {
            {
                let k = r.range(4);
                rand_tree(&mut r, k, 0, 2, true)
            }
        };
        let want = ser(&s).contains(&ser(&cand));
        sub_true += want as usize;
        assert_eq!(is_subtree(&s, &cand), want);
    }
    assert!(
        sym_true > 100 && sub_true > 100,
        "both outcomes must be exercised"
    );
}

fn is_balanced_naive(t: &T) -> bool {
    match t {
        None => true,
        Some(n) => {
            height(&n.left).abs_diff(height(&n.right)) <= 1
                && is_balanced_naive(&n.left)
                && is_balanced_naive(&n.right)
        }
    }
}

// Q6: the answers are in paths_and_shapes.rs, under the Q6 banner.
pub fn q6() {
    assert!(
        is_balanced(&t(&[3, 9, 20, N, N, 15, 7]))
            && !is_balanced(&t(&[1, 2, 2, 3, 3, N, N, 4, 4]))
            && is_balanced(&None)
    );
    let (mut yes, mut no) = (0, 0);
    let mut r = Rng(0x1006);
    for _ in 0..2000 {
        let n = r.range(20);
        let tr = {
            let b = r.range(3) != 0;
            rand_tree(&mut r, n, 0, 9, b)
        };
        let b = is_balanced(&tr);
        assert_eq!(b, is_balanced_naive(&tr));
        if b { yes += 1 } else { no += 1 }
    }
    assert!(yes > 100 && no > 100, "{yes} {no}");
}

// Q7: the answers are in paths_and_shapes.rs, under the Q7 banner.
pub fn q7() {
    assert_eq!(max_path_sum(&t(&[-10, 9, 20, N, N, 15, 7])), Some(42));
    assert_eq!(max_path_sum(&t(&[-3])), Some(-3));
    assert_eq!(max_path_sum(&t(&[-3, -1, -2])), Some(-1));
    assert_eq!(diameter(&t(&[1, 2, 3, 4, 5])), 3);
    assert_eq!(diameter(&None), 0);
    let mut r = Rng(0x1007);
    for _ in 0..2000 {
        let n = r.range(13);
        let tr = rt(&mut r, n, -9, 9);
        let a = to_arena(&tr);
        let (mut best_len, mut best_sum) = (0, None::<i32>);
        for u in 0..a.val.len() {
            for v in u..a.val.len() {
                let p = path_nodes(&a, u, v);
                best_len = best_len.max(p.len() - 1);
                let s: i32 = p.iter().map(|&i| a.val[i]).sum();
                best_sum = Some(best_sum.map_or(s, |b| b.max(s)));
            }
        }
        assert_eq!(diameter(&tr), best_len);
        assert_eq!(max_path_sum(&tr), best_sum);
    }
}

// Q8: the answers are in paths_and_shapes.rs, under the Q8 banner.
pub fn q8() {
    let x = t(&[5, 4, 8, 11, N, 13, 4, 7, 2, N, N, 5, 1]);
    assert!(has_path_sum(&x, 22));
    assert_eq!(
        path_sum_all(&x, 22),
        vec![vec![5, 4, 11, 2], vec![5, 8, 4, 5]]
    );
    assert!(!has_path_sum(&t(&[1, 2]), 1) && !has_path_sum(&None, 0));
    let mut r = Rng(0x1008);
    for _ in 0..2000 {
        let n = r.range(14);
        let tr = rt(&mut r, n, -3, 5);
        let target = r.int(-4, 12);
        let mut o: Vec<Vec<i32>> = root_leaf_paths(&tr)
            .into_iter()
            .filter(|p| p.iter().sum::<i32>() == target)
            .collect();
        let mut got = path_sum_all(&tr, target);
        o.sort();
        got.sort();
        assert_eq!(got, o);
        assert_eq!(has_path_sum(&tr, target), !o.is_empty());
    }
}

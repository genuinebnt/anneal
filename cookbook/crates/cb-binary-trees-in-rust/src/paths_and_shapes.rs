//! Q5 to Q8: questions about a tree's shape and its paths. Same, symmetric and subtree checks, height balance
//! in one pass, diameter and maximum path sum, and root-to-leaf path sums.

use crate::corpus::tree::T;

// ---------------------------------------------------------------------------------------------------------------------
// Q5. (a) Are two trees identical (same shape AND values)? (b) Is a tree symmetric (a mirror of itself)? (c) Is `sub` a subtree of `root`
// (a node of root whose whole subtree equals sub)? Approaches: (a) simultaneous recursion; (b) `mirror(a, b)` recursion comparing a.left
// with b.right; (c) for each node of root run (a): O(n*m); or compare preorder serialisations with null markers (substring test; needs a
// delimiter before each token, otherwise "12" matches "2"). Rust wrinkle: `match (a, b)` on a pair of `&Option<Box<_>>` covers all four
// null/non-null cases in 4 lines. Mistakes: comparing only values (shape must match), forgetting the null markers in serialisation.
// Follow-ups: do (c) in O(n+m) with hashing (Merkle) or KMP on the serialisation.
// ---------------------------------------------------------------------------------------------------------------------
pub(crate) fn same_tree(a: &T, b: &T) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => {
            x.val == y.val && same_tree(&x.left, &y.left) && same_tree(&x.right, &y.right)
        }
        _ => false,
    }
}

fn is_mirror(a: &T, b: &T) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => {
            x.val == y.val && is_mirror(&x.left, &y.right) && is_mirror(&x.right, &y.left)
        }
        _ => false,
    }
}

pub(crate) fn is_symmetric(t: &T) -> bool {
    t.as_ref().is_none_or(|n| is_mirror(&n.left, &n.right))
}

pub(crate) fn is_subtree(root: &T, sub: &T) -> bool {
    same_tree(root, sub)
        || root
            .as_ref()
            .is_some_and(|n| is_subtree(&n.left, sub) || is_subtree(&n.right, sub))
}

// ---------------------------------------------------------------------------------------------------------------------
// Q6. Is a binary tree height-balanced (every node's subtree heights differ by at most 1)? Do it in O(n), not O(n^2).
// Naive: at each node call `height` twice, recurse on children: O(n^2) on a skewed tree. Optimal: ONE post-order pass returning the height,
// or -1 as an "unbalanced" sentinel that short-circuits upward (so we also stop early). O(n) time, O(h) space.
// Rust wrinkle: encode the sentinel in `Option<usize>` (`None` = unbalanced) with `?`: no magic -1 needed and the early exit is automatic.
// Mistakes: checking only the root; checking balance only locally without recursing. Follow-ups: AVL rotations; build a balanced tree (Q15).
// ---------------------------------------------------------------------------------------------------------------------
fn balanced_height(t: &T) -> Option<usize> {
    match t {
        None => Some(0),
        Some(n) => {
            let (l, r) = (balanced_height(&n.left)?, balanced_height(&n.right)?);
            if l.abs_diff(r) > 1 {
                None
            } else {
                Some(1 + l.max(r))
            }
        }
    }
}

pub(crate) fn is_balanced(t: &T) -> bool {
    balanced_height(t).is_some()
}

// ---------------------------------------------------------------------------------------------------------------------
// Q7. (a) Diameter: the number of EDGES on the longest path between any two nodes (not necessarily through the root).
// (b) Maximum path sum: a path is any connected node sequence going up then down, no node twice; values may be negative; return the max sum.
// [-10,9,20,null,null,15,7] -> 42 (15+20+7). Approach (both): ONE post-order pass; each call returns the best DOWNWARD chain through the node
// and updates a global best with the best path that BENDS at the node (left + right + self). (a) returns height, best = l + r. (b) returns
// n.val + max(0, best child gain) so negative branches are dropped, best = n.val + max(0,l) + max(0,r). O(n) time, O(h) space.
// Rust wrinkle: the "global" is a `&mut` accumulator parameter (no `static`, no `Cell` needed). Mistakes: returning the bent path upward
// (a path can't fork), clamping with 0 on the wrong side, initialising best to 0 (all-negative trees must return the largest single node).
// Follow-ups: print the path; n-ary tree; tree with edge weights.
// ---------------------------------------------------------------------------------------------------------------------
pub(crate) fn diameter(t: &T) -> usize {
    fn go(t: &T, best: &mut usize) -> usize {
        match t {
            None => 0,
            Some(n) => {
                let (l, r) = (go(&n.left, best), go(&n.right, best));
                *best = (*best).max(l + r);
                1 + l.max(r)
            }
        }
    }
    let mut b = 0;
    go(t, &mut b);
    b
}

pub(crate) fn max_path_sum(t: &T) -> Option<i32> {
    fn go(t: &T, best: &mut i32) -> i32 {
        match t {
            None => 0,
            Some(n) => {
                let (l, r) = (go(&n.left, best).max(0), go(&n.right, best).max(0));
                *best = (*best).max(n.val + l + r);
                n.val + l.max(r)
            }
        }
    }
    let mut b = i32::MIN;
    go(t, &mut b);
    t.as_ref().map(|_| b)
}

// ---------------------------------------------------------------------------------------------------------------------
// Q8. Path sum I: does a ROOT-TO-LEAF path sum to target? Path sum II: return all such paths. [5,4,8,11,null,13,4,7,2,null,null,5,1], 22 ->
// true; paths [[5,4,11,2],[5,8,4,5]]. Approach: DFS subtracting from the target; at a leaf test remaining == 0. II keeps one shared `Vec` as the
// current path with push/pop (backtracking) and clones only when a solution is found. O(n) time (O(n log n) with copies), O(h) space.
// Mistakes: treating a non-leaf with remaining == 0 as success (e.g. [1,2], target 1 is FALSE); `None` returning true for target 0.
// Rust wrinkle: the output `Vec<Vec<i32>>` and the scratch path are `&mut` parameters; no borrowed references escape.
// Follow-ups: Path Sum III (any downward path: prefix-sum HashMap); count paths; return only the number.
// ---------------------------------------------------------------------------------------------------------------------
pub(crate) fn has_path_sum(t: &T, target: i32) -> bool {
    match t {
        None => false,
        Some(n) => {
            let rem = target - n.val;
            if n.left.is_none() && n.right.is_none() {
                rem == 0
            } else {
                has_path_sum(&n.left, rem) || has_path_sum(&n.right, rem)
            }
        }
    }
}

pub(crate) fn path_sum_all(t: &T, target: i32) -> Vec<Vec<i32>> {
    fn go(t: &T, rem: i32, path: &mut Vec<i32>, out: &mut Vec<Vec<i32>>) {
        if let Some(n) = t {
            path.push(n.val);
            let rem = rem - n.val;
            if n.left.is_none() && n.right.is_none() {
                if rem == 0 {
                    out.push(path.clone());
                }
            } else {
                go(&n.left, rem, path, out);
                go(&n.right, rem, path, out);
            }
            path.pop();
        }
    }
    let mut out = vec![];
    go(t, target, &mut vec![], &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::tree::{N, t};

    #[test]
    fn max_path_sum_of_an_all_negative_tree_is_its_largest_value() {
        assert_eq!(max_path_sum(&t(&[-3])), Some(-3));
        assert_eq!(max_path_sum(&t(&[-2, -1])), Some(-1));
        assert_eq!(max_path_sum(&None), None);
    }

    #[test]
    fn diameter_need_not_pass_through_the_root() {
        // the longest path (4 edges) runs through node 2, not through the root 1
        let tr = t(&[1, 2, N, 3, 4, 5, N, N, 6]);
        assert_eq!(diameter(&tr), 4);
    }
}

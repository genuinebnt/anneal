//! Q1 to Q4: the walks. Inorder, preorder and postorder three ways (recursive, explicit stack, Morris), level
//! order with its zigzag and right-side-view variants, maximum and minimum depth, and inverting a tree.

use std::collections::VecDeque;

use crate::corpus::tree::{Arena, T, Tree};

// ---------------------------------------------------------------------------------------------------------------------
// Q1. Traversals. Inorder/preorder/postorder of [1,null,2,3] are [1,3,2] / [1,2,3] / [3,2,1] (the left child of 2 is 3).
// Approaches: recursive (O(n) time, O(h) stack); iterative with an explicit stack (same bounds, but the stack lives on the heap so it
// survives depth 100k, see Q24); Morris threading (O(n) time, O(1) extra space): temporarily point each predecessor's `right` at the node.
// Rust wrinkles: (1) the iterative stack holds `&Tree` borrowed with `as_deref()`, no ownership change. (2) Morris writes a pointer back to
// an ANCESTOR, which makes a cycle: with `Box` (unique ownership) that is not expressible, so we run it on the index arena (or Rc<RefCell>).
// (3) postorder iteratively = preorder variant (root, right, left) reversed: the easy trick; the "real" one-stack version needs a last-visited flag.
// Interviewer is testing: can you convert recursion to a stack, and do you know the inorder = sorted for a BST fact. Mistakes: forgetting to
// restore the threaded pointers; pushing the right child before the left in preorder. Follow-ups: successor/predecessor, iterator over a BST (Q10).
// ---------------------------------------------------------------------------------------------------------------------
pub(crate) fn inorder_iter(t: &T) -> Vec<i32> {
    let (mut out, mut st, mut cur) = (vec![], vec![], t.as_deref());
    while cur.is_some() || !st.is_empty() {
        while let Some(n) = cur {
            st.push(n);
            cur = n.left.as_deref();
        }
        let n = st.pop().unwrap();
        out.push(n.val);
        cur = n.right.as_deref();
    }
    out
}

pub(crate) fn preorder_iter(t: &T) -> Vec<i32> {
    let (mut out, mut st) = (vec![], vec![]);
    st.extend(t.as_deref());
    while let Some(n) = st.pop() {
        out.push(n.val);
        st.extend(n.right.as_deref()); // right first so left pops first
        st.extend(n.left.as_deref());
    }
    out
}

pub(crate) fn postorder_iter(t: &T) -> Vec<i32> {
    let (mut out, mut st) = (vec![], vec![]);
    st.extend(t.as_deref());
    while let Some(n) = st.pop() {
        out.push(n.val); // root, right, left ...
        st.extend(n.left.as_deref());
        st.extend(n.right.as_deref());
    }
    out.reverse(); // ... reversed = left, right, root
    out
}

pub(crate) fn morris(a: &Arena, want_inorder: bool) -> Vec<i32> {
    let (left, mut right) = (a.left.clone(), a.right.clone());
    let (mut out, mut cur) = (vec![], a.root);
    while let Some(c) = cur {
        match left[c] {
            None => {
                out.push(a.val[c]);
                cur = right[c];
            }
            Some(l) => {
                let mut p = l;
                while let Some(r) = right[p] {
                    if r == c {
                        break;
                    }
                    p = r;
                }
                if right[p] == Some(c) {
                    right[p] = None; // second visit: remove the thread, go right
                    if want_inorder {
                        out.push(a.val[c]);
                    }
                    cur = right[c];
                } else {
                    right[p] = Some(c); // first visit: thread predecessor -> c, descend left
                    if !want_inorder {
                        out.push(a.val[c]);
                    }
                    cur = Some(l);
                }
            }
        }
    }
    assert_eq!(right, a.right, "Morris must restore every pointer");
    out
}

// ---------------------------------------------------------------------------------------------------------------------
// Q2. Level order: [3,9,20,null,null,15,7] -> [[3],[9,20],[15,7]]. Zigzag: alternate direction per level -> [[3],[20,9],[15,7]].
// Right-side view: the last node of each level -> [3,20,7]. Approach: BFS with a `VecDeque<&Tree>`; process `q.len()` nodes per round to
// separate levels. O(n) time, O(width) space. Rust wrinkle: the queue stores borrowed `&Tree` (cheap, no clone, no Rc), `as_deref()`
// turns `Option<Box<Tree>>` into `Option<&Tree>`; `q.len()` is read once before the inner loop.
// Mistakes: reading `q.len()` inside the loop condition; reversing the wrong levels in zigzag (reverse levels 1,3,5...).
// Follow-ups: bottom-up level order; average per level; connect next pointers; DFS solution with a depth parameter (the oracle in checks/traversals.rs).
// ---------------------------------------------------------------------------------------------------------------------
pub(crate) fn level_order(t: &T) -> Vec<Vec<i32>> {
    let mut out = vec![];
    let mut q: VecDeque<&Tree> = VecDeque::new();
    q.extend(t.as_deref());
    while !q.is_empty() {
        let mut lvl = vec![];
        for _ in 0..q.len() {
            let n = q.pop_front().unwrap();
            lvl.push(n.val);
            q.extend(n.left.as_deref());
            q.extend(n.right.as_deref());
        }
        out.push(lvl);
    }
    out
}

pub(crate) fn zigzag(t: &T) -> Vec<Vec<i32>> {
    let mut l = level_order(t);
    for (i, lvl) in l.iter_mut().enumerate() {
        if i % 2 == 1 {
            lvl.reverse();
        }
    }
    l
}

pub(crate) fn right_view(t: &T) -> Vec<i32> {
    level_order(t).iter().map(|l| *l.last().unwrap()).collect()
}

// ---------------------------------------------------------------------------------------------------------------------
// Q3. Maximum depth (nodes on the longest root-to-leaf path) and MINIMUM depth (nearest LEAF). [3,9,20,null,null,15,7] -> 3 and 2.
// Approach: recursion, O(n) time, O(h) space; min depth by BFS stops at the first leaf (O(n) worst, often much less).
// Classic trap: for min depth a node with ONE child is not a leaf, so `1 + min(left, right)` wrongly returns 1 for [1,2]; you must take the
// existing side. Rust wrinkle: `match (&n.left, &n.right)` on references handles the four shapes without moving anything.
// Follow-ups: iterative max depth (level_order().len()); depth of n-ary tree; depth without recursion (Q24).
// ---------------------------------------------------------------------------------------------------------------------
pub(crate) fn max_depth(t: &T) -> usize {
    t.as_ref()
        .map_or(0, |n| 1 + max_depth(&n.left).max(max_depth(&n.right)))
}

pub(crate) fn min_depth(t: &T) -> usize {
    match t {
        None => 0,
        Some(n) => match (&n.left, &n.right) {
            (None, None) => 1,
            (Some(_), None) => 1 + min_depth(&n.left),
            (None, Some(_)) => 1 + min_depth(&n.right),
            (Some(_), Some(_)) => 1 + min_depth(&n.left).min(min_depth(&n.right)),
        },
    }
}

pub(crate) fn min_depth_bfs(t: &T) -> usize {
    let mut q: VecDeque<(&Tree, usize)> = t.as_deref().map(|n| (n, 1)).into_iter().collect();
    while let Some((n, d)) = q.pop_front() {
        if n.left.is_none() && n.right.is_none() {
            return d;
        }
        q.extend(n.left.as_deref().map(|c| (c, d + 1)));
        q.extend(n.right.as_deref().map(|c| (c, d + 1)));
    }
    0
}

// ---------------------------------------------------------------------------------------------------------------------
// Q4. Invert a binary tree (swap left and right everywhere). [4,2,7,1,3,6,9] -> [4,7,2,9,6,3,1]. O(n) time, O(h) space.
// Rust wrinkle: `std::mem::swap(&mut n.left, &mut n.right)` swaps two fields of the same node without clones or `take()`.
// Recursion takes `&mut Option<Box<Tree>>`; the iterative form keeps `&mut Box<Tree>` on a stack (fine: each pointee is a distinct node, so
// the borrows never overlap). With `Rc<RefCell>` (Q22) the same swap needs `borrow_mut()`.
// Mistakes: swapping values instead of subtrees; swapping only at the root. Follow-up: check symmetry (Q5); mirror in place on an n-ary tree.
// ---------------------------------------------------------------------------------------------------------------------
pub(crate) fn invert(t: &mut T) {
    if let Some(n) = t {
        std::mem::swap(&mut n.left, &mut n.right);
        invert(&mut n.left);
        invert(&mut n.right);
    }
}

pub(crate) fn invert_iter(t: &mut T) {
    let mut st: Vec<&mut Box<Tree>> = vec![];
    st.extend(t.as_mut());
    while let Some(n) = st.pop() {
        std::mem::swap(&mut n.left, &mut n.right);
        st.extend(n.left.as_mut());
        st.extend(n.right.as_mut());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::tree::{N, t, to_arena};

    #[test]
    fn morris_gives_inorder_and_preorder_without_a_stack() {
        // [1,null,2,3]: the left child of 2 is 3
        let a = to_arena(&t(&[1, N, 2, 3]));
        assert_eq!(morris(&a, true), vec![1, 3, 2]);
        assert_eq!(morris(&a, false), vec![1, 2, 3]);
    }

    #[test]
    fn min_depth_counts_only_leaves() {
        // the root has one child, so it is not a leaf: the nearest leaf is two levels down
        assert_eq!(min_depth(&t(&[1, 2])), 2);
        assert_eq!(max_depth(&t(&[1, 2])), 2);
    }
}

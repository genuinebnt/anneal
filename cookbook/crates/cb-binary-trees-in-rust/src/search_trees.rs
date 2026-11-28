//! Q9 to Q12: binary search trees. Validate with bounds, the kth smallest value, the lowest common ancestor,
//! and insert and delete through `&mut Option<Box<Tree>>` slots.

use crate::corpus::tree::{T, Tree, leaf};

// ---------------------------------------------------------------------------------------------------------------------
// Q9. Validate a BST: left subtree values < node < right subtree values for EVERY node (strict, no duplicates). [5,1,4,null,null,3,6] -> false.
// Wrong answer everyone gives first: check only `left.val < val < right.val` (parent-child). It accepts [5,4,6,null,null,3,7] where 3 sits in
// 5's right subtree. Correct: (1) pass an open interval (lo, hi) down: O(n) time, O(h) space; (2) inorder must be strictly increasing (keep `prev`).
// Rust wrinkle: bounds are `Option<i32>` (None = unbounded); using `i32::MIN/MAX` as sentinels breaks when a node holds exactly that value
// (tested in checks/search_trees.rs). Mistakes: `<=` vs `<` with duplicates; using i32 sentinels. Follow-ups: allow duplicates on one side; count BST subtrees.
// ---------------------------------------------------------------------------------------------------------------------
pub(crate) fn is_bst(t: &T) -> bool {
    fn go(t: &T, lo: Option<i32>, hi: Option<i32>) -> bool {
        match t {
            None => true,
            Some(n) => {
                lo.is_none_or(|l| n.val > l)
                    && hi.is_none_or(|h| n.val < h)
                    && go(&n.left, lo, Some(n.val))
                    && go(&n.right, Some(n.val), hi)
            }
        }
    }
    go(t, None, None)
}

pub(crate) fn is_bst_inorder(t: &T) -> bool {
    let (mut st, mut cur, mut prev) = (vec![], t.as_deref(), None::<i32>);
    while cur.is_some() || !st.is_empty() {
        while let Some(n) = cur {
            st.push(n);
            cur = n.left.as_deref();
        }
        let n = st.pop().unwrap();
        if prev.is_some_and(|p| p >= n.val) {
            return false;
        }
        prev = Some(n.val);
        cur = n.right.as_deref();
    }
    true
}

pub(crate) fn is_bst_parent_only(t: &T) -> bool {
    t.as_ref().is_none_or(|n| {
        n.left.as_ref().is_none_or(|l| l.val < n.val)
            && n.right.as_ref().is_none_or(|r| r.val > n.val)
            && is_bst_parent_only(&n.left)
            && is_bst_parent_only(&n.right)
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// Q10. Kth smallest element in a BST (1-indexed), k <= n. [3,1,4,null,2], k=1 -> 1. Approach: iterative inorder, stop after the k-th pop:
// O(h + k) time, O(h) space. Follow-up (the real question): the tree is modified often and k varies: store subtree sizes in every node
// (order-statistic tree): O(h) per query. Rust wrinkle: the same `&Tree` stack as Q1; early `return` leaves the stack to be dropped.
// Mistakes: collecting the full inorder (O(n)); off-by-one with 0- vs 1-indexing.
// ---------------------------------------------------------------------------------------------------------------------
pub(crate) fn kth_smallest(t: &T, mut k: usize) -> Option<i32> {
    let (mut st, mut cur) = (vec![], t.as_deref());
    while cur.is_some() || !st.is_empty() {
        while let Some(n) = cur {
            st.push(n);
            cur = n.left.as_deref();
        }
        let n = st.pop()?;
        k -= 1;
        if k == 0 {
            return Some(n.val);
        }
        cur = n.right.as_deref();
    }
    None
}

// ---------------------------------------------------------------------------------------------------------------------
// Q11. Lowest common ancestor of p and q (a node may be its own ancestor). General tree and BST. [3,5,1,6,2,0,8,null,null,7,4], p=5, q=1 -> 3;
// p=5, q=4 -> 5. General: post-order, return the node if it is p or q; if both sides return something the current node is the LCA: O(n) time,
// O(h) space. BST: walk down: both smaller go left, both larger go right, else split point: O(h) time, O(1) space (iterative).
// Rust wrinkle: the function returns `Option<&'a Tree>` borrowed from the input (lifetime `'a` ties the result to the tree, no clone);
// `match (l, r)` merges the two answers. Mistakes: assuming the BST property in the general version; assuming both nodes exist (follow-up).
// Follow-ups: with parent pointers (Q23), many queries (Euler tour + RMQ, binary lifting), LCA of k nodes.
// ---------------------------------------------------------------------------------------------------------------------
#[allow(clippy::needless_lifetimes)] // the named lifetime is the point here: see the Rust wrinkle above
pub(crate) fn lca<'a>(t: Option<&'a Tree>, p: i32, q: i32) -> Option<&'a Tree> {
    let n = t?;
    if n.val == p || n.val == q {
        return Some(n);
    }
    match (lca(n.left.as_deref(), p, q), lca(n.right.as_deref(), p, q)) {
        (Some(_), Some(_)) => Some(n),
        (x, None) => x,
        (None, y) => y,
    }
}

pub(crate) fn lca_bst(t: &T, p: i32, q: i32) -> Option<i32> {
    let mut cur = t.as_deref();
    while let Some(n) = cur {
        if p < n.val && q < n.val {
            cur = n.left.as_deref();
        } else if p > n.val && q > n.val {
            cur = n.right.as_deref();
        } else {
            return Some(n.val);
        }
    }
    None
}

// ---------------------------------------------------------------------------------------------------------------------
// Q12. BST insert and delete. Insert: walk down comparing, attach at the first empty slot (O(h)). Delete has THREE cases: (1) leaf: remove;
// (2) one child: replace the node by that child; (3) two children: replace the value by the inorder successor (minimum of the right subtree)
// and remove the successor from the right subtree (or symmetric predecessor). O(h) time. Duplicates are ignored on insert.
// Rust wrinkle: both functions take `&mut Option<Box<Tree>>` (the SLOT that holds the node), so "replace this node by its child" is just
// `*slot = child`: no parent pointer, no special-casing the root. Deleting needs the node moved out (`slot.take()`) before the slot is
// reassigned, because `n` borrowed from the slot must be dead first. `take_min` detaches the minimum and splices in its right child.
// Mistakes: forgetting to re-link the successor's right child; deleting the root; leaking the old node (Rust frees it for you).
// Follow-ups: AVL/red-black rebalancing; iterative versions (see Q21); delete by predecessor alternately to avoid skew.
// ---------------------------------------------------------------------------------------------------------------------
pub(crate) fn bst_insert(t: &mut T, v: i32) -> bool {
    match t {
        None => {
            *t = leaf(v);
            true
        }
        Some(n) => {
            if v < n.val {
                bst_insert(&mut n.left, v)
            } else if v > n.val {
                bst_insert(&mut n.right, v)
            } else {
                false
            }
        }
    }
}

pub(crate) fn bst_contains(t: &T, v: i32) -> bool {
    let mut cur = t.as_deref();
    while let Some(n) = cur {
        cur = if v < n.val {
            n.left.as_deref()
        } else if v > n.val {
            n.right.as_deref()
        } else {
            return true;
        };
    }
    false
}

fn take_min(slot: &mut T) -> Option<i32> {
    if slot.as_ref()?.left.is_some() {
        take_min(&mut slot.as_mut().unwrap().left)
    } else {
        let mut n = slot.take()?;
        *slot = n.right.take(); // the successor's right subtree takes its place
        Some(n.val)
    }
}

pub(crate) fn bst_delete(slot: &mut T, v: i32) -> bool {
    let Some(n) = slot else { return false };
    if v < n.val {
        return bst_delete(&mut n.left, v);
    }
    if v > n.val {
        return bst_delete(&mut n.right, v);
    }
    let mut node = slot.take().unwrap(); // found: n is dead from here on
    match (node.left.take(), node.right.take()) {
        (None, None) => {}                                    // case 1: leaf
        (Some(c), None) | (None, Some(c)) => *slot = Some(c), // case 2: one child
        (Some(l), Some(r)) => {
            // case 3: two children
            let mut right = Some(r);
            node.val = take_min(&mut right).unwrap();
            node.left = Some(l);
            node.right = right;
            *slot = Some(node);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::bst_from;
    use crate::corpus::tree::{N, ino, t};

    #[test]
    fn parent_only_check_accepts_a_tree_the_bounds_check_rejects() {
        // 3 sits in 5's right subtree, so this is not a BST, but every parent-child pair looks fine
        let tr = t(&[5, 4, 6, N, N, 3, 7]);
        assert!(is_bst_parent_only(&tr));
        assert!(!is_bst(&tr));
    }

    #[test]
    fn deleting_a_node_with_two_children_keeps_the_order() {
        let mut tr = bst_from(&[50, 30, 70, 20, 40, 60, 80]);
        assert!(bst_delete(&mut tr, 50));
        assert!(!bst_delete(&mut tr, 50));
        assert_eq!(ino(&tr), vec![20, 30, 40, 60, 70, 80]);
        assert!(is_bst(&tr));
    }
}

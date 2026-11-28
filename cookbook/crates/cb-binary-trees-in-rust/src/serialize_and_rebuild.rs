//! Q13 to Q17: turning trees into other things and back. Serialize and deserialize, build from preorder and
//! inorder, a balanced BST from sorted values, flatten in place, and counting a complete tree in O(log^2 n).

use std::collections::HashMap;

use crate::corpus::tree::{T, node};

// ---------------------------------------------------------------------------------------------------------------------
// Q13. Serialize a binary tree to a string and deserialize it back (any format). Approach: preorder with a `#` marker for null:
// "1,2,#,#,3,4,#,#,5,#,#"; deserialize by consuming tokens recursively (a preorder with null markers determines the tree uniquely). O(n)
// time and space. Alternative: level-order like LeetCode (`levels` in corpus/tree.rs). Both round-trip in the check, including negative values.
// Rust wrinkle: the deserializer takes `&mut impl Iterator<Item = &str>` so the recursion shares one cursor; no index juggling, no clones.
// Mistakes: omitting null markers (ambiguous), splitting on a delimiter that may appear in values, deep recursion on skewed input
// (iterate with a stack for 100k+ levels). Follow-ups: serialize a BST compactly (preorder alone suffices); n-ary trees; binary encoding.
// ---------------------------------------------------------------------------------------------------------------------
pub(crate) fn serialize(t: &T) -> String {
    fn go(t: &T, out: &mut Vec<String>) {
        match t {
            None => out.push("#".into()),
            Some(n) => {
                out.push(n.val.to_string());
                go(&n.left, out);
                go(&n.right, out);
            }
        }
    }
    let mut v = vec![];
    go(t, &mut v);
    v.join(",")
}

pub(crate) fn deserialize(s: &str) -> T {
    fn go<'a>(it: &mut impl Iterator<Item = &'a str>) -> T {
        match it.next() {
            None | Some("#") => None,
            Some(x) => {
                let left = go(it);
                let right = go(it);
                node(x.parse().unwrap(), left, right)
            }
        }
    }
    go(&mut s.split(','))
}

// ---------------------------------------------------------------------------------------------------------------------
// Q14. Build a binary tree from its preorder and inorder traversals (all values distinct). preorder [3,9,20,15,7], inorder [9,3,15,20,7] ->
// [3,9,20,null,null,15,7]. Approach: preorder's next element is the root; its position in inorder splits the left/right subtrees. A HashMap
// value -> inorder index makes the split O(1): O(n) time and space (the naive `position` scan is O(n^2)). Build left first, then right,
// advancing one shared preorder cursor. Rust wrinkle: indices (`lo..hi` into the inorder array) instead of slice copies; the cursor is
// `&mut usize`. Mistakes: building right before left (cursor order!); copying slices (O(n^2)). Follow-ups: inorder+postorder (root from the
// back, build right first); why preorder+postorder is ambiguous; BST from preorder only.
// ---------------------------------------------------------------------------------------------------------------------
pub(crate) fn build_pre_in(pre: &[i32], ino: &[i32]) -> T {
    fn go(pre: &[i32], pi: &mut usize, pos: &HashMap<i32, usize>, lo: usize, hi: usize) -> T {
        if lo >= hi {
            return None;
        }
        let v = pre[*pi];
        *pi += 1;
        let m = pos[&v];
        let left = go(pre, pi, pos, lo, m);
        let right = go(pre, pi, pos, m + 1, hi);
        node(v, left, right)
    }
    let pos: HashMap<i32, usize> = ino.iter().enumerate().map(|(i, &v)| (v, i)).collect();
    go(pre, &mut 0, &pos, 0, ino.len())
}

// ---------------------------------------------------------------------------------------------------------------------
// Q15. Convert a sorted array to a height-balanced BST (heights of subtrees differ by <= 1). [-10,-3,0,5,9] -> [0,-3,9,-10,null,5].
// Approach: the middle element is the root; recurse on the halves: O(n) time, O(log n) stack. For a sorted LINKED LIST (no random access)
// the trick is to build in INORDER: `build(iter, n)` makes the left subtree from the first n/2 items, takes the next item as the root, then
// builds the right: O(n) time without finding middles (the "slow/fast pointer" solution is O(n log n)). Rust wrinkle: a slice split
// `&v[..m]`, `&v[m+1..]` is free (no copy); the list variant consumes any `Iterator`, so it works on a linked list's `iter()` as well.
// Mistakes: (lo+hi)/2 overflow in other languages; building unbalanced by always taking the first element. Follow-ups: balance an existing BST.
// ---------------------------------------------------------------------------------------------------------------------
pub(crate) fn sorted_to_bst(v: &[i32]) -> T {
    if v.is_empty() {
        return None;
    }
    let m = v.len() / 2;
    node(v[m], sorted_to_bst(&v[..m]), sorted_to_bst(&v[m + 1..]))
}

pub(crate) fn sorted_iter_to_bst(it: &mut impl Iterator<Item = i32>, n: usize) -> T {
    if n == 0 {
        return None;
    }
    let left = sorted_iter_to_bst(it, n / 2);
    let v = it.next().unwrap();
    let right = sorted_iter_to_bst(it, n - n / 2 - 1);
    node(v, left, right)
}

// ---------------------------------------------------------------------------------------------------------------------
// Q16. Flatten a binary tree to a "linked list" IN PLACE using the right pointers, in preorder; every left must become null.
// [1,2,5,3,4,null,6] -> 1->2->3->4->5->6. Approaches: (1) preorder into a Vec then relink: O(n) space. (2) reverse postorder with a `prev`
// pointer: visit right, then left, then the node, setting node.right = prev: O(n) time, O(h) space. (3) Morris-style: O(1) space.
// Rust wrinkle: we do (2) FUNCTIONALLY: `flat(tree, rest)` returns the flattened tree followed by `rest`. Ownership moves through the call
// (`take()` both children, flatten the right one first against `rest`, then the left one against that result, then hook it under the node), so
// there are no aliasing pointers and no `prev` variable. Mistakes: forgetting `left = None`; linking before saving the right child.
// ---------------------------------------------------------------------------------------------------------------------
fn flat(t: T, rest: T) -> T {
    match t {
        None => rest,
        Some(mut n) => {
            let (l, r) = (n.left.take(), n.right.take());
            let tail = flat(r, rest);
            n.right = flat(l, tail);
            Some(n)
        }
    }
}

pub(crate) fn flatten_tree(t: T) -> T {
    flat(t, None)
}

// ---------------------------------------------------------------------------------------------------------------------
// Q17. Count the nodes of a COMPLETE binary tree faster than O(n). Approach: measure the leftmost depth and the rightmost depth. If equal,
// the tree is perfect: 2^h - 1 nodes (no recursion). Otherwise 1 + count(left) + count(right); at every level at least one side is perfect, so
// only one recursive call does real work: O(log n) levels * O(log n) depth measurements = O(log^2 n). Rust wrinkle: depth is measured by
// walking `as_deref()` links; a `steps` counter proves the bound (no global state). Mistakes: counting with plain recursion (O(n)); using
// `pow` with floating point (use shifts). Follow-up: implement by binary search on the last level using the bit path of the index.
// ---------------------------------------------------------------------------------------------------------------------
pub(crate) fn count_complete(t: &T, steps: &mut usize) -> usize {
    let depth = |go_left: bool, steps: &mut usize| {
        let (mut d, mut c) = (0, t.as_deref());
        while let Some(n) = c {
            d += 1;
            *steps += 1;
            c = if go_left {
                n.left.as_deref()
            } else {
                n.right.as_deref()
            };
        }
        d
    };
    let (lh, rh) = (depth(true, steps), depth(false, steps));
    if lh == rh {
        return (1usize << lh) - 1;
    }
    match t {
        Some(n) => 1 + count_complete(&n.left, steps) + count_complete(&n.right, steps),
        None => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::tree::{N, t};

    #[test]
    fn preorder_with_null_markers_round_trips() {
        assert_eq!(serialize(&None), "#");
        assert!(deserialize("#").is_none());
        let s = serialize(&t(&[1, 2, 3, N, N, 4, 5]));
        assert_eq!(s, "1,2,#,#,3,4,#,#,5,#,#");
        assert_eq!(serialize(&deserialize(&s)), s);
    }

    #[test]
    fn a_perfect_tree_is_counted_from_two_walks() {
        // left and right depths are equal at the root, so the answer is 2^3 - 1 without visiting the other nodes
        let tr = t(&[1, 2, 3, 4, 5, 6, 7]);
        let mut steps = 0;
        assert_eq!(count_complete(&tr, &mut steps), 7);
        assert_eq!(steps, 6);
    }
}

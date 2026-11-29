//! Q18 to Q20: three harder ones. A tree to a circular doubly linked list in place, vertical order, and recovering
//! a BST in which two values were swapped.

use std::collections::{BTreeMap, VecDeque};

use crate::corpus::tree::{Arena, T, Tree};

// ---------------------------------------------------------------------------------------------------------------------
// Q18. Convert a BST/binary tree into a sorted CIRCULAR DOUBLY LINKED list IN PLACE: use `left` as prev and `right` as next, in inorder.
// Approach: iterative inorder; keep `prev`; for each visited node link prev<->node; at the end link the tail back to the head: O(n) time,
// O(h) space. Rust wrinkle: a doubly linked structure cannot be built from `Box` children (a node would need two owners), so the nodes are
// ARENA INDICES (`Option<usize>`) and re-linking is plain assignment. We must read a node's original `right` BEFORE overwriting it.
// Mistakes: overwriting `right` before descending; forgetting to close the ring; returning the root instead of the leftmost node.
// Follow-ups: do it recursively; split the list back into a balanced BST in O(n).
// ---------------------------------------------------------------------------------------------------------------------
pub(crate) fn tree_to_dll(a: &mut Arena) -> Option<usize> {
    let (mut st, mut cur, mut prev, mut head) = (vec![], a.root, None::<usize>, None::<usize>);
    while cur.is_some() || !st.is_empty() {
        while let Some(c) = cur {
            st.push(c);
            cur = a.left[c];
        }
        let n = st.pop().unwrap();
        let next_cur = a.right[n]; // read before rewiring
        match prev {
            Some(p) => {
                a.right[p] = Some(n);
                a.left[n] = Some(p);
            }
            None => {
                head = Some(n);
                a.left[n] = None;
            }
        }
        prev = Some(n);
        cur = next_cur;
    }
    if let (Some(h), Some(tl)) = (head, prev) {
        a.left[h] = Some(tl);
        a.right[tl] = Some(h);
    }
    head
}

// ---------------------------------------------------------------------------------------------------------------------
// Q19. Vertical order traversal: group nodes by column (root = 0, left child = col-1, right child = col+1), columns left to right; inside a
// column order by row (top to bottom), ties by value. [3,9,20,null,null,15,7] -> [[9],[3,15],[20],[7]]. Approach: BFS carrying (col, row),
// collect into a `BTreeMap<col, Vec<(row, val)>>` (sorted keys for free), sort each column. O(n log n) time. Rust wrinkle: `BTreeMap` gives
// ordered iteration so no min/max column bookkeeping; `entry().or_default()` replaces the "if absent insert vec" dance. Mistakes: DFS without
// tracking rows (wrong order inside a column); ties by insertion order instead of value (LeetCode 987 sorts by value).
// ---------------------------------------------------------------------------------------------------------------------
pub(crate) fn vertical_order(t: &T) -> Vec<Vec<i32>> {
    let mut cols: BTreeMap<i32, Vec<(usize, i32)>> = BTreeMap::new();
    let mut q: VecDeque<(&Tree, i32, usize)> =
        t.as_deref().map(|n| (n, 0, 0)).into_iter().collect();
    while let Some((n, c, row)) = q.pop_front() {
        cols.entry(c).or_default().push((row, n.val));
        q.extend(n.left.as_deref().map(|l| (l, c - 1, row + 1)));
        q.extend(n.right.as_deref().map(|r| (r, c + 1, row + 1)));
    }
    cols.into_values()
        .map(|mut v| {
            v.sort();
            v.into_iter().map(|x| x.1).collect()
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------------
// Q20. Exactly two nodes of a BST were swapped by mistake; restore the tree WITHOUT changing its structure. Idea: in the inorder sequence
// a swap creates one descent (adjacent swap) or two descents (far apart). First violation's LARGER element and last violation's SMALLER
// element are the culprits. O(n) time, O(h) space with an explicit stack (Morris gives O(1)). Then swap the two VALUES.
// Rust wrinkle: the read-only inorder borrows the tree (`&Tree` stack); only after that borrow ends do we mutate through `&mut`, which is
// exactly the two-phase "find, then fix" shape the borrow checker wants (no two live pointers into the tree at once).
// Mistakes: assuming two violations always exist (adjacent swap has one: [3,2] case); swapping the wrong pair; comparing with `>=`.
// ---------------------------------------------------------------------------------------------------------------------
pub(crate) fn swap_vals(t: &mut T, a: i32, b: i32) {
    if let Some(n) = t {
        if n.val == a {
            n.val = b;
        } else if n.val == b {
            n.val = a;
        }
        swap_vals(&mut n.left, a, b);
        swap_vals(&mut n.right, a, b);
    }
}

pub(crate) fn recover_tree(t: &mut T) {
    let (mut first, mut second, mut prev) = (None::<i32>, None::<i32>, None::<i32>);
    {
        let (mut st, mut cur) = (vec![], t.as_deref());
        while cur.is_some() || !st.is_empty() {
            while let Some(n) = cur {
                st.push(n);
                cur = n.left.as_deref();
            }
            let n = st.pop().unwrap();
            if let Some(p) = prev
                && p > n.val
            {
                if first.is_none() {
                    first = Some(p);
                }
                second = Some(n.val);
            }
            prev = Some(n.val);
            cur = n.right.as_deref();
        }
    }
    if let (Some(a), Some(b)) = (first, second) {
        swap_vals(t, a, b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::tree::{levels, t, to_arena};

    #[test]
    fn circular_list_links_both_ends() {
        let mut a = to_arena(&t(&[4, 2, 5, 1, 3]));
        let head = tree_to_dll(&mut a).unwrap();
        let mut vals = vec![];
        let mut cur = head;
        for _ in 0..5 {
            vals.push(a.val[cur]);
            cur = a.right[cur].unwrap();
        }
        assert_eq!(vals, vec![1, 2, 3, 4, 5]);
        assert_eq!(cur, head, "next of the tail is the head");
        assert_eq!(
            a.val[a.left[head].unwrap()],
            5,
            "prev of the head is the tail"
        );
    }

    #[test]
    fn recover_swaps_back_two_values_in_place() {
        // 1 and 3 were swapped in [2,1,3]
        let mut tr = t(&[2, 3, 1]);
        recover_tree(&mut tr);
        assert_eq!(levels(&tr), levels(&t(&[2, 1, 3])));
    }
}

//! Q21 to Q24: questions about Rust itself. The borrow patterns of recursive `Option<Box<Tree>>` code,
//! LeetCode's `Option<Rc<RefCell<TreeNode>>>`, parent links with `Rc` and `Weak`, and why a 100,000-level
//! tree crashes recursive code.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use crate::corpus::tree::{T, Tree, leaf};

// ---------------------------------------------------------------------------------------------------------------------
// Q21. Which borrow-checker patterns do recursive functions over `Option<Box<Tree>>` use? The four to know (all tested in checks/rust_ownership.rs):
//  (1) READ-ONLY recursion takes `&T` and uses `as_ref().map_or(..)` / `match t { None => .., Some(n) => .. }`: `n` is `&Box<Tree>`.
//  (2) MUTATION takes `&mut T` (the slot) and `if let Some(n) = t { n.val += d; recurse(&mut n.left) ... }`.
//  (3) TRAVERSAL WITHOUT RECURSION: `as_deref()` converts `&Option<Box<Tree>>` into `Option<&Tree>`, which is Copy, so cursors and `Vec<&Tree>`
//      stacks are cheap and several can coexist (shared borrows).
//  (4) DESCEND-AND-REPLACE with a `&mut Option<Box<Tree>>` cursor: `while cur.is_some() { cur = &mut cur.as_mut().unwrap().left }` and finally
//      `*cur = Some(new)`; the `while let Some(n) = cur` spelling moves the cursor and fails after the loop.
// Rust wrinkle summary: you cannot hold `&mut` to a node and its child's parent at once, so algorithms are written in terms of SLOTS (the
// Option holding a node) and `take()`, not parent pointers. `Option::map` returns new owned data (e.g. cloning a tree); `Option::take` moves out.
// ---------------------------------------------------------------------------------------------------------------------
pub(crate) fn sum_tree(t: &T) -> i64 {
    t.as_ref()
        .map_or(0, |n| n.val as i64 + sum_tree(&n.left) + sum_tree(&n.right))
}

pub(crate) fn add_all(t: &mut T, d: i32) {
    if let Some(n) = t {
        n.val += d;
        add_all(&mut n.left, d);
        add_all(&mut n.right, d);
    }
}

pub(crate) fn leftmost(t: &T) -> Option<&i32> {
    let mut cur = t.as_deref()?;
    while let Some(l) = cur.left.as_deref() {
        cur = l;
    }
    Some(&cur.val)
}

pub(crate) fn insert_iter(t: &mut T, v: i32) {
    let mut cur = t;
    while cur.is_some() {
        let n = cur.as_mut().unwrap();
        cur = if v < n.val { &mut n.left } else { &mut n.right };
    }
    *cur = leaf(v);
}

// ---------------------------------------------------------------------------------------------------------------------
// Q22. LeetCode's Rust tree type is `Option<Rc<RefCell<TreeNode>>>`. How do you work with it? (a) Traversal: `node.borrow()` gives a `Ref`
// that must be dropped before you `borrow_mut()` the same node; clone the child `Rc` (a refcount bump, NOT a copy of the subtree) to keep it
// beyond the borrow. (b) Mutation: `node.borrow_mut().left = ...`. (c) `Rc::clone(&x)` shares ONE node (mutations through either handle are
// visible, `Rc::strong_count` rises); a DEEP COPY must rebuild every node. (d) Why `RefCell`? `Rc` alone is immutable; RefCell moves the
// borrow rules to RUNTIME, so a second `borrow_mut()` while one is alive PANICS ("already borrowed") instead of failing to compile.
// Interviewer is testing: do you know the type is unavoidable on LeetCode, but that in your own code `Option<Box<_>>` is simpler and faster
// (no counts, no runtime checks). Mistakes: holding `borrow()` across a recursive call that mutates the same node; `unwrap()` on a shared Rc
// inside `Rc::try_unwrap`. Follow-up: Rc cycles leak (use Weak, Q23). Its check tests every function here against its Box twin.
// ---------------------------------------------------------------------------------------------------------------------
pub(crate) struct RcTree {
    pub(crate) val: i32,
    pub(crate) left: R,
    pub(crate) right: R,
}

type R = Option<Rc<RefCell<RcTree>>>;

pub(crate) fn to_rc(t: &T) -> R {
    t.as_ref().map(|n| {
        Rc::new(RefCell::new(RcTree {
            val: n.val,
            left: to_rc(&n.left),
            right: to_rc(&n.right),
        }))
    })
}

pub(crate) fn from_rc(r: &R) -> T {
    r.as_ref().map(|n| {
        let b = n.borrow();
        Box::new(Tree {
            val: b.val,
            left: from_rc(&b.left),
            right: from_rc(&b.right),
        })
    })
}

pub(crate) fn max_depth_rc(r: &R) -> usize {
    r.as_ref().map_or(0, |n| {
        let b = n.borrow();
        1 + max_depth_rc(&b.left).max(max_depth_rc(&b.right))
    })
}

pub(crate) fn invert_rc(r: &R) {
    if let Some(n) = r {
        let mut b = n.borrow_mut();
        let (l, rr) = (b.left.take(), b.right.take());
        b.left = rr;
        b.right = l;
        invert_rc(&b.left); // children are different RefCells, so these borrows are fine
        invert_rc(&b.right);
    }
}

pub(crate) fn inorder_rc(root: &R) -> Vec<i32> {
    let (mut out, mut st, mut cur) = (vec![], vec![], root.clone());
    while cur.is_some() || !st.is_empty() {
        while let Some(n) = cur {
            let l = n.borrow().left.clone();
            st.push(n);
            cur = l;
        }
        let n: Rc<RefCell<RcTree>> = st.pop().unwrap();
        out.push(n.borrow().val);
        cur = n.borrow().right.clone();
    }
    out
}

pub(crate) fn lca_rc(r: &R, p: i32, q: i32) -> R {
    let n = r.as_ref()?;
    if n.borrow().val == p || n.borrow().val == q {
        return r.clone(); // Rc::clone: a new handle to the SAME node
    }
    let (l, rr) = (
        lca_rc(&n.borrow().left, p, q),
        lca_rc(&n.borrow().right, p, q),
    );
    match (l, rr) {
        (Some(_), Some(_)) => r.clone(),
        (x, None) => x,
        (None, y) => y,
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q23. Give every node a PARENT pointer (needed for LCA with parent links, successor queries, "walk to root"). A child owns nothing of its
// parent, so the parent link must be non-owning: `Weak<Node>`. Children are strong (`Rc`) and parent links weak, so there is no reference
// cycle: dropping the root frees the whole tree (a strong parent<->child pair would leak forever). Reading a parent is `weak.upgrade()`,
// which returns `Option<Rc<_>>` (None if the parent is already gone). Cost: counts, runtime checks, `RefCell` for the late-bound fields
// (the Rc must exist before children can point at it). Approach for the LCA: lift the deeper node until depths match, then lift both:
// O(h) time, O(1) space (same shape as the list-intersection trick). Mistakes: `Rc` parent pointers (leak); `unwrap()` on `upgrade()`.
// Follow-up: arena/index trees (parent = usize) avoid all of this and are the preferred design for big trees.
// ---------------------------------------------------------------------------------------------------------------------
pub(crate) struct PNode {
    pub(crate) val: i32,
    pub(crate) parent: RefCell<Weak<PNode>>,
    pub(crate) left: RefCell<Option<Rc<PNode>>>,
    pub(crate) right: RefCell<Option<Rc<PNode>>>,
}

pub(crate) fn to_parented(t: &T, parent: &Weak<PNode>) -> Option<Rc<PNode>> {
    t.as_ref().map(|n| {
        let me = Rc::new(PNode {
            val: n.val,
            parent: RefCell::new(parent.clone()),
            left: RefCell::new(None),
            right: RefCell::new(None),
        });
        let w = Rc::downgrade(&me);
        *me.left.borrow_mut() = to_parented(&n.left, &w);
        *me.right.borrow_mut() = to_parented(&n.right, &w);
        me
    })
}

pub(crate) fn find_p(n: &Rc<PNode>, v: i32) -> Option<Rc<PNode>> {
    if n.val == v {
        return Some(n.clone());
    }
    let l = n.left.borrow().as_ref().and_then(|c| find_p(c, v));
    l.or_else(|| n.right.borrow().as_ref().and_then(|c| find_p(c, v)))
}

fn depth_p(n: &Rc<PNode>) -> usize {
    let (mut d, mut cur) = (0, n.parent.borrow().upgrade());
    while let Some(p) = cur {
        d += 1;
        cur = p.parent.borrow().upgrade();
    }
    d
}

pub(crate) fn lca_parent(a: &Rc<PNode>, b: &Rc<PNode>) -> Rc<PNode> {
    let (mut x, mut y) = (a.clone(), b.clone());
    let (mut dx, mut dy) = (depth_p(&x), depth_p(&y));
    while dx > dy {
        let p = x.parent.borrow().upgrade().unwrap();
        x = p;
        dx -= 1;
    }
    while dy > dx {
        let p = y.parent.borrow().upgrade().unwrap();
        y = p;
        dy -= 1;
    }
    while !Rc::ptr_eq(&x, &y) {
        let (px, py) = (
            x.parent.borrow().upgrade().unwrap(),
            y.parent.borrow().upgrade().unwrap(),
        );
        x = px;
        y = py;
    }
    x
}

// ---------------------------------------------------------------------------------------------------------------------
// Q24. Why does a 100,000-level-deep tree crash a recursive solution, and which parts of your code are affected? A skewed tree (a linked list
// in disguise) has height n. Every recursive function (height, inorder, invert, even the compiler-generated Drop!) uses one stack frame per
// level; ~100 bytes * 100k blows an 8 MB main stack, a 2 MB thread stack, and certainly the 256 KiB its check uses. Stack overflow is an ABORT in
// Rust (not a catchable panic), so this recipe never runs the recursive version on it. Fixes: (1) iterative traversals with a heap `Vec` stack
// (`inorder_iter`, `level_order`, Morris on indices); (2) a custom iterative `Drop` (the one on `Tree` in corpus/tree.rs); (3) in production,
// balance the tree. Its check (q24 in checks/rust_ownership.rs) builds a 100,000-deep left spine, then traverses, measures and drops it
// on a thread with only 256 KiB of stack.
// Mistakes: assuming "O(h) space" is small (h can be n); deriving Clone/Debug/PartialEq (all recursive) on a deep tree type.
// ---------------------------------------------------------------------------------------------------------------------
// Q24 has no answer of its own: its check runs the iterative answers of Q1, Q2 and Q4 and the iterative Drop on a deep tree.

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::tree::t;

    #[test]
    fn rc_clone_shares_the_node_and_a_second_borrow_mut_fails() {
        let a = to_rc(&t(&[1, 2, 3]));
        let b = a.clone(); // a refcount bump, not a copy
        b.as_ref().unwrap().borrow_mut().val = 10;
        assert_eq!(a.as_ref().unwrap().borrow().val, 10);
        let node = a.as_ref().unwrap();
        let _held = node.borrow_mut();
        assert!(
            node.try_borrow_mut().is_err(),
            "a second borrow_mut would panic"
        );
    }

    #[test]
    fn weak_parent_links_do_not_keep_the_tree_alive() {
        let root = to_parented(&t(&[1, 2, 3]), &Weak::new()).unwrap();
        let leaf = Rc::downgrade(&find_p(&root, 2).unwrap());
        assert_eq!(
            leaf.upgrade()
                .unwrap()
                .parent
                .borrow()
                .upgrade()
                .unwrap()
                .val,
            1
        );
        drop(root);
        assert!(
            leaf.upgrade().is_none(),
            "dropping the root frees the children"
        );
    }
}

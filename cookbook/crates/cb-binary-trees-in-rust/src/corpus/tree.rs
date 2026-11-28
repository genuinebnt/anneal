//! The tree every question uses: `Option<Box<Tree>>`, with an iterative `Drop` so a deep tree cannot overflow the
//! stack. Also the LeetCode-style level-order builder (`t(&[3, 9, 20, N, N, 15, 7])`), the plain recursive
//! traversals the checks use as oracles, and an index (arena) view of a tree for the questions that need cycles
//! or parent links.

use std::collections::VecDeque;

/// Idiomatic Rust tree: each node OWNS its children through `Option<Box<_>>`. No Rc, no RefCell, no lifetimes in the type.
pub(crate) struct Tree {
    pub(crate) val: i32,
    pub(crate) left: T,
    pub(crate) right: T,
}

pub(crate) type T = Option<Box<Tree>>;

/// Like `ListNode` in the linked-list recipe, the derived Drop would recurse once per level; a 100,000-deep tree overflows the stack.
/// This Drop flattens the work onto a heap `Vec` (children are `take()`n so each node drops with no children).
impl Drop for Tree {
    fn drop(&mut self) {
        let mut stack: Vec<Box<Tree>> = Vec::new();
        stack.extend(self.left.take());
        stack.extend(self.right.take());
        while let Some(mut n) = stack.pop() {
            stack.extend(n.left.take());
            stack.extend(n.right.take());
        }
    }
}

pub(crate) fn node(v: i32, l: T, r: T) -> T {
    Some(Box::new(Tree {
        val: v,
        left: l,
        right: r,
    }))
}

pub(crate) fn leaf(v: i32) -> T {
    node(v, None, None)
}

/// LeetCode notation: `[1,2,3,null,null,4]` is level order with `None` for missing children (children of missing nodes are not listed).
pub(crate) fn from_levels(v: &[Option<i32>]) -> T {
    if v.is_empty() || v[0].is_none() {
        return None;
    }
    // arena of (val, left, right) built by BFS, then converted bottom-up so each Box is created once with its children
    let mut ar: Vec<(i32, Option<usize>, Option<usize>)> = vec![(v[0].unwrap(), None, None)];
    let mut q = VecDeque::from([0usize]);
    let mut i = 1;
    while let Some(p) = q.pop_front() {
        for side in 0..2 {
            if i >= v.len() {
                break;
            }
            if let Some(x) = v[i] {
                ar.push((x, None, None));
                let id = ar.len() - 1;
                if side == 0 {
                    ar[p].1 = Some(id)
                } else {
                    ar[p].2 = Some(id)
                }
                q.push_back(id);
            }
            i += 1;
        }
    }
    let mut slots: Vec<T> = (0..ar.len()).map(|_| None).collect();
    for id in (0..ar.len()).rev() {
        let (val, l, r) = ar[id];
        let left = l.and_then(|c| slots[c].take());
        let right = r.and_then(|c| slots[c].take());
        slots[id] = node(val, left, right);
    }
    slots[0].take()
}

pub(crate) fn lv(v: &[i32]) -> Vec<Option<i32>> {
    v.iter()
        .map(|&x| if x == i32::MIN { None } else { Some(x) })
        .collect()
}

pub(crate) const N: i32 = i32::MIN; // "null" marker for the shorthand below

pub(crate) fn t(v: &[i32]) -> T {
    from_levels(&lv(v))
}

pub(crate) fn levels(t: &T) -> Vec<Option<i32>> {
    let mut out = Vec::new();
    let mut q: VecDeque<Option<&Tree>> = VecDeque::new();
    q.push_back(t.as_deref());
    while let Some(x) = q.pop_front() {
        match x {
            None => out.push(None),
            Some(n) => {
                out.push(Some(n.val));
                q.push_back(n.left.as_deref());
                q.push_back(n.right.as_deref());
            }
        }
    }
    while out.last() == Some(&None) {
        out.pop();
    }
    out
}

pub(crate) fn clone_tree(t: &T) -> T {
    t.as_ref().map(|n| {
        Box::new(Tree {
            val: n.val,
            left: clone_tree(&n.left),
            right: clone_tree(&n.right),
        })
    })
}

pub(crate) fn size(t: &T) -> usize {
    t.as_ref().map_or(0, |n| 1 + size(&n.left) + size(&n.right))
}

pub(crate) fn height(t: &T) -> usize {
    t.as_ref()
        .map_or(0, |n| 1 + height(&n.left).max(height(&n.right)))
}

// plain recursive traversals: the ORACLES for everything traversal-shaped
fn pre_rec(t: &T, o: &mut Vec<i32>) {
    if let Some(n) = t {
        o.push(n.val);
        pre_rec(&n.left, o);
        pre_rec(&n.right, o);
    }
}

fn in_rec(t: &T, o: &mut Vec<i32>) {
    if let Some(n) = t {
        in_rec(&n.left, o);
        o.push(n.val);
        in_rec(&n.right, o);
    }
}

fn post_rec(t: &T, o: &mut Vec<i32>) {
    if let Some(n) = t {
        post_rec(&n.left, o);
        post_rec(&n.right, o);
        o.push(n.val);
    }
}

pub(crate) fn pre(t: &T) -> Vec<i32> {
    let mut o = vec![];
    pre_rec(t, &mut o);
    o
}

pub(crate) fn ino(t: &T) -> Vec<i32> {
    let mut o = vec![];
    in_rec(t, &mut o);
    o
}

pub(crate) fn post(t: &T) -> Vec<i32> {
    let mut o = vec![];
    post_rec(t, &mut o);
    o
}

/// Index view of a tree (preorder ids, parent and depth arrays): used for Morris (needs temporary cycles, impossible with Box), the
/// all-pairs oracles, and the doubly linked list question, where "pointers" are just `usize`.
pub(crate) struct Arena {
    pub(crate) val: Vec<i32>,
    pub(crate) left: Vec<Option<usize>>,
    pub(crate) right: Vec<Option<usize>>,
    pub(crate) parent: Vec<Option<usize>>,
    pub(crate) depth: Vec<usize>,
    pub(crate) root: Option<usize>,
}

pub(crate) fn to_arena(t: &T) -> Arena {
    fn go(t: &T, p: Option<usize>, d: usize, a: &mut Arena) -> Option<usize> {
        let n = t.as_ref()?;
        let id = a.val.len();
        a.val.push(n.val);
        a.left.push(None);
        a.right.push(None);
        a.parent.push(p);
        a.depth.push(d);
        let l = go(&n.left, Some(id), d + 1, a);
        let r = go(&n.right, Some(id), d + 1, a);
        a.left[id] = l;
        a.right[id] = r;
        Some(id)
    }
    let mut a = Arena {
        val: vec![],
        left: vec![],
        right: vec![],
        parent: vec![],
        depth: vec![],
        root: None,
    };
    a.root = go(t, None, 0, &mut a);
    a
}

pub(crate) fn path_nodes(a: &Arena, mut u: usize, mut v: usize) -> Vec<usize> {
    let (mut lp, mut rp) = (vec![], vec![]);
    while a.depth[u] > a.depth[v] {
        lp.push(u);
        u = a.parent[u].unwrap();
    }
    while a.depth[v] > a.depth[u] {
        rp.push(v);
        v = a.parent[v].unwrap();
    }
    while u != v {
        lp.push(u);
        rp.push(v);
        u = a.parent[u].unwrap();
        v = a.parent[v].unwrap();
    }
    lp.push(u);
    lp.extend(rp.into_iter().rev());
    lp
}

/// every root-to-leaf path, found with an explicit stack (oracle for depth and path-sum questions)
pub(crate) fn root_leaf_paths(t: &T) -> Vec<Vec<i32>> {
    let mut out = vec![];
    let mut st: Vec<(&Tree, Vec<i32>)> = vec![];
    if let Some(n) = t.as_deref() {
        st.push((n, vec![n.val]));
    }
    while let Some((n, p)) = st.pop() {
        if n.left.is_none() && n.right.is_none() {
            out.push(p.clone());
        }
        for c in [n.left.as_deref(), n.right.as_deref()]
            .into_iter()
            .flatten()
        {
            let mut q = p.clone();
            q.push(c.val);
            st.push((c, q));
        }
    }
    out
}

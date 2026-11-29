//! Design (c), the persistent rope: the document is an immutable tree of `Arc` nodes. An edit rebuilds only the path
//! to the change and shares everything else, so a snapshot is one pointer copy.

use std::collections::HashSet;
use std::sync::Arc;

use crate::ops::{Coalescer, Editor, Op};

pub(crate) enum Node {
    Leaf(String),
    Branch {
        left: Arc<Node>,
        right: Arc<Node>,
        len: usize,
        depth: u32,
    },
}

type Rope = Option<Arc<Node>>; // None = empty document

fn rlen(r: &Rope) -> usize {
    match r.as_deref() {
        None => 0,
        Some(Node::Leaf(s)) => s.len(),
        Some(Node::Branch { len, .. }) => *len,
    }
}

fn depth(n: &Node) -> u32 {
    match n {
        Node::Leaf(_) => 0,
        Node::Branch { depth, .. } => *depth,
    }
}

fn leaf(s: &str) -> Rope {
    if s.is_empty() {
        None
    } else {
        Some(Arc::new(Node::Leaf(s.to_owned())))
    }
}

fn join(a: Rope, b: Rope) -> Rope {
    match (a, b) {
        (None, x) | (x, None) => x,
        (Some(l), Some(r)) => {
            let (len, d) = (
                rlen(&Some(l.clone())) + rlen(&Some(r.clone())),
                1 + depth(&l).max(depth(&r)),
            );
            Some(Arc::new(Node::Branch {
                left: l,
                right: r,
                len,
                depth: d,
            }))
        }
    }
}

/// split at byte `at`; untouched subtrees are reused by cloning their Arc (a pointer copy), only the spine is rebuilt
fn split(n: &Arc<Node>, at: usize) -> (Rope, Rope) {
    match &**n {
        Node::Leaf(s) => match at {
            0 => (None, Some(n.clone())),
            a if a >= s.len() => (Some(n.clone()), None),
            a => (leaf(&s[..a]), leaf(&s[a..])),
        },
        Node::Branch { left, right, .. } => {
            let ll = rlen(&Some(left.clone()));
            if at < ll {
                let (a, b) = split(left, at);
                (a, join(b, Some(right.clone())))
            } else if at == ll {
                (Some(left.clone()), Some(right.clone()))
            } else {
                let (a, b) = split(right, at - ll);
                (join(Some(left.clone()), a), b)
            }
        }
    }
}

pub(crate) fn leaves(n: &Arc<Node>, out: &mut Vec<Arc<Node>>) {
    match &**n {
        Node::Leaf(_) => out.push(n.clone()),
        Node::Branch { left, right, .. } => {
            leaves(left, out);
            leaves(right, out);
        }
    }
}

pub(crate) fn build(ls: &[Arc<Node>]) -> Rope {
    match ls.len() {
        0 => None,
        1 => Some(ls[0].clone()),
        n => join(build(&ls[..n / 2]), build(&ls[n / 2..])),
    }
}

/// repeated splits make the tree lopsided; rebuild the spine over the SAME leaves when it gets deep
fn rebalance(r: Rope) -> Rope {
    match &r {
        Some(n) if depth(n) > 40 => {
            let mut ls = vec![];
            leaves(n, &mut ls);
            build(&ls)
        }
        _ => r,
    }
}

fn rope_text(r: &Rope, out: &mut String) {
    match r.as_deref() {
        None => {}
        Some(Node::Leaf(s)) => out.push_str(s),
        Some(Node::Branch { left, right, .. }) => {
            rope_text(&Some(left.clone()), out);
            rope_text(&Some(right.clone()), out);
        }
    }
}

pub(crate) fn rope_apply(r: &Rope, op: &Op) -> Rope {
    let out = match op {
        Op::Insert { pos, text } => {
            let (a, b) = r.as_ref().map_or((None, None), |n| split(n, *pos));
            join(join(a, leaf(text)), b)
        }
        Op::Delete { pos, len } => {
            let (a, rest) = r.as_ref().map_or((None, None), |n| split(n, *pos));
            let (_, c) = rest.as_ref().map_or((None, None), |n| split(n, *len));
            join(a, c)
        }
    };
    rebalance(out)
}

/// distinct nodes reachable from the given roots: shared nodes count once, which is the whole point
pub(crate) fn unique_node_bytes(roots: &[&Rope]) -> usize {
    fn walk(n: &Arc<Node>, seen: &mut HashSet<*const Node>, bytes: &mut usize) {
        if !seen.insert(Arc::as_ptr(n)) {
            return; // already counted via another snapshot
        }
        *bytes += size_of::<Node>();
        match &**n {
            Node::Leaf(s) => *bytes += s.len(),
            Node::Branch { left, right, .. } => {
                walk(left, seen, bytes);
                walk(right, seen, bytes);
            }
        }
    }
    let (mut seen, mut bytes) = (HashSet::new(), 0);
    for r in roots.iter().copied().flatten() {
        walk(r, &mut seen, &mut bytes);
    }
    bytes
}

pub(crate) struct PersistentEditor {
    doc: Rope,
    undo: Vec<Rope>, // each snapshot is ONE Arc clone
    redo: Vec<Rope>,
    co: Coalescer,
}

impl PersistentEditor {
    pub(crate) fn new(initial: &str) -> Self {
        PersistentEditor {
            doc: leaf(initial),
            undo: vec![],
            redo: vec![],
            co: Coalescer::default(),
        }
    }
}

impl Editor for PersistentEditor {
    fn name(&self) -> &'static str {
        "persistent"
    }
    fn edit(&mut self, op: &Op) {
        if !self.co.merges(op) {
            self.undo.push(self.doc.clone()); // O(1)
        }
        self.redo.clear();
        self.doc = rope_apply(&self.doc, op);
    }
    fn undo(&mut self) -> bool {
        self.co.reset();
        let Some(prev) = self.undo.pop() else {
            return false;
        };
        self.redo.push(std::mem::replace(&mut self.doc, prev));
        true
    }
    fn redo(&mut self) -> bool {
        self.co.reset();
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(std::mem::replace(&mut self.doc, next));
        true
    }
    fn text(&self) -> String {
        let mut s = String::with_capacity(rlen(&self.doc));
        rope_text(&self.doc, &mut s);
        s
    }
    fn entries(&self) -> usize {
        self.undo.len() + self.redo.len()
    }
    fn history_bytes(&self) -> usize {
        let roots: Vec<&Rope> = self.undo.iter().chain(&self.redo).collect();
        unique_node_bytes(&roots) + roots.len() * size_of::<Rope>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(r: &Rope) -> String {
        let mut s = String::new();
        rope_text(r, &mut s);
        s
    }

    #[test]
    fn an_edit_leaves_the_old_version_untouched() {
        let v1 = leaf("hello world");
        let v2 = rope_apply(
            &v1,
            &Op::Insert {
                pos: 5,
                text: ",".into(),
            },
        );
        let v3 = rope_apply(&v2, &Op::Delete { pos: 0, len: 7 });
        assert_eq!(text_of(&v1), "hello world");
        assert_eq!(text_of(&v2), "hello, world");
        assert_eq!(text_of(&v3), "world");
    }

    #[test]
    fn many_edits_keep_the_tree_shallow() {
        let mut r = leaf("x");
        for i in 0..2000 {
            r = rope_apply(
                &r,
                &Op::Insert {
                    pos: i % 7,
                    text: "ab".into(),
                },
            );
        }
        assert_eq!(rlen(&r), 1 + 2 * 2000);
        assert!(depth(r.as_ref().unwrap()) <= 41, "rebalance caps the depth");
    }
}

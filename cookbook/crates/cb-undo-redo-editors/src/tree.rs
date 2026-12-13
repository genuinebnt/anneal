//! Design (e), the undo tree: undo followed by a new edit starts a branch instead of dropping the redo stack, so every
//! state stays reachable.

use crate::ops::{Coalescer, Editor, Op, apply_op, inverse};

pub(crate) struct TNode {
    parent: usize,
    op: Op,
    inv: Op,
    pub(crate) children: Vec<usize>,
    redo: Option<usize>, // which child `redo` follows: the one most recently created or visited
}

pub(crate) struct TreeEditor {
    text: String,
    pub(crate) nodes: Vec<TNode>,
    pub(crate) cur: usize,
    co: Coalescer,
}

impl TreeEditor {
    pub(crate) fn new(initial: &str) -> Self {
        let root = TNode {
            parent: 0,
            op: Op::Delete { pos: 0, len: 0 },
            inv: Op::Delete { pos: 0, len: 0 },
            children: vec![],
            redo: None,
        };
        TreeEditor {
            text: initial.into(),
            nodes: vec![root],
            cur: 0,
            co: Coalescer::default(),
        }
    }

    fn step_up(&mut self) -> bool {
        if self.cur == 0 {
            return false;
        }
        let inv = self.nodes[self.cur].inv.clone();
        apply_op(&mut self.text, &inv);
        let p = self.nodes[self.cur].parent;
        self.nodes[p].redo = Some(self.cur);
        self.cur = p;
        true
    }

    fn step_down(&mut self, child: usize) {
        let op = self.nodes[child].op.clone();
        apply_op(&mut self.text, &op);
        self.nodes[self.cur].redo = Some(child);
        self.cur = child;
    }

    /// jump to ANY state: undo to the lowest common ancestor, then replay down the other branch
    pub(crate) fn goto(&mut self, target: usize) {
        self.co.reset();
        let mut path = vec![target];
        while *path.last().unwrap() != 0 {
            path.push(self.nodes[*path.last().unwrap()].parent);
        }
        while !path.contains(&self.cur) {
            self.step_up();
        }
        let lca = path.iter().position(|&n| n == self.cur).unwrap();
        for &n in path[..lca].iter().rev() {
            self.step_down(n);
        }
    }
}

impl Editor for TreeEditor {
    fn name(&self) -> &'static str {
        "undo tree"
    }
    fn edit(&mut self, op: &Op) {
        let inv = inverse(&self.text, op);
        if self.co.merges(op) {
            let top = &mut self.nodes[self.cur];
            if let (
                Op::Insert { text: t, .. },
                Op::Delete { len, .. },
                Op::Insert { text: add, .. },
            ) = (&mut top.op, &mut top.inv, op)
            {
                t.push_str(add);
                *len += add.len();
            }
        } else {
            // never truncate: the old redo line stays as a sibling branch
            let id = self.nodes.len();
            self.nodes.push(TNode {
                parent: self.cur,
                op: op.clone(),
                inv,
                children: vec![],
                redo: None,
            });
            self.nodes[self.cur].children.push(id);
            self.nodes[self.cur].redo = Some(id);
            self.cur = id;
        }
        apply_op(&mut self.text, op);
    }
    fn undo(&mut self) -> bool {
        self.co.reset();
        self.step_up()
    }
    fn redo(&mut self) -> bool {
        self.co.reset();
        match self.nodes[self.cur].redo {
            Some(c) => {
                self.step_down(c);
                true
            }
            None => false,
        }
    }
    fn text(&self) -> String {
        self.text.clone()
    }
    fn entries(&self) -> usize {
        self.nodes.len() - 1
    }
    fn history_bytes(&self) -> usize {
        let t = |o: &Op| {
            if let Op::Insert { text, .. } = o {
                text.len()
            } else {
                0
            }
        };
        self.nodes
            .iter()
            .map(|n| size_of::<TNode>() + t(&n.op) + t(&n.inv) + n.children.len() * 8)
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goto_walks_across_branches_through_the_common_ancestor() {
        let mut t = TreeEditor::new("");
        t.edit(&Op::Insert {
            pos: 0,
            text: "a".into(),
        }); // node 1: "a"
        t.undo();
        t.edit(&Op::Insert {
            pos: 0,
            text: "b".into(),
        }); // node 2: "b", a sibling of node 1
        t.edit(&Op::Delete { pos: 0, len: 1 }); // node 3: "", below node 2
        assert_eq!(t.nodes.len(), 4);
        t.goto(1);
        assert_eq!(t.text(), "a");
        t.goto(3);
        assert_eq!(t.text(), "");
        t.goto(2);
        assert_eq!(t.text(), "b");
        t.goto(0);
        assert_eq!(t.text(), "");
    }
}

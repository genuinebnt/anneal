//! Design (a), the command pattern: each edit stores its inverse, so undo applies the inverse and redo applies the edit
//! again. Tiny entries, but every operation needs a correct inverse.

use crate::ops::{Coalescer, Editor, Op, apply_op, inverse};

pub(crate) struct Cmd {
    op: Op,
    inv: Op,
}

pub(crate) struct CommandEditor {
    text: String,
    pub(crate) undo: Vec<Cmd>,
    pub(crate) redo: Vec<Cmd>,
    co: Coalescer,
}

impl CommandEditor {
    pub(crate) fn new(initial: &str) -> Self {
        CommandEditor {
            text: initial.into(),
            undo: vec![],
            redo: vec![],
            co: Coalescer::default(),
        }
    }
}

impl Editor for CommandEditor {
    fn name(&self) -> &'static str {
        "command"
    }
    fn edit(&mut self, op: &Op) {
        let inv = inverse(&self.text, op);
        if self.co.merges(op) {
            // extend the top command instead of pushing a new one: one undo now removes the whole burst
            let top = self
                .undo
                .last_mut()
                .expect("a burst continues an existing command");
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
            self.undo.push(Cmd {
                op: op.clone(),
                inv,
            });
        }
        self.redo.clear();
        apply_op(&mut self.text, op);
    }
    fn undo(&mut self) -> bool {
        self.co.reset();
        let Some(c) = self.undo.pop() else {
            return false;
        };
        apply_op(&mut self.text, &c.inv);
        self.redo.push(c);
        true
    }
    fn redo(&mut self) -> bool {
        self.co.reset();
        let Some(c) = self.redo.pop() else {
            return false;
        };
        apply_op(&mut self.text, &c.op);
        self.undo.push(c);
        true
    }
    fn text(&self) -> String {
        self.text.clone()
    }
    fn entries(&self) -> usize {
        self.undo.len() + self.redo.len()
    }
    fn history_bytes(&self) -> usize {
        let op_bytes = |o: &Op| {
            size_of::<Op>()
                + if let Op::Insert { text, .. } = o {
                    text.len()
                } else {
                    0
                }
        };
        self.undo
            .iter()
            .chain(&self.redo)
            .map(|c| op_bytes(&c.op) + op_bytes(&c.inv))
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_edit_after_undo_drops_the_redo_stack() {
        let mut ed = CommandEditor::new("ab");
        ed.edit(&Op::Delete { pos: 0, len: 1 });
        assert!(ed.undo());
        assert_eq!(ed.text(), "ab");
        ed.edit(&Op::Insert {
            pos: 2,
            text: "c".into(),
        });
        assert!(!ed.redo(), "a linear history forgets the undone delete");
        assert_eq!(ed.text(), "abc");
        assert_eq!(ed.entries(), 1);
    }
}

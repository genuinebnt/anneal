//! Design (b), the memento: copy the whole document per undo step. Trivial and obviously correct, but each entry costs
//! O(document).

use crate::ops::{Coalescer, Editor, Op, apply_op};

pub(crate) struct MementoEditor {
    text: String,
    undo: Vec<String>,
    redo: Vec<String>,
    co: Coalescer,
}

impl MementoEditor {
    pub(crate) fn new(initial: &str) -> Self {
        MementoEditor {
            text: initial.into(),
            undo: vec![],
            redo: vec![],
            co: Coalescer::default(),
        }
    }
}

impl Editor for MementoEditor {
    fn name(&self) -> &'static str {
        "memento"
    }
    fn edit(&mut self, op: &Op) {
        if !self.co.merges(op) {
            self.undo.push(self.text.clone()); // O(document) per history entry
        }
        self.redo.clear();
        apply_op(&mut self.text, op);
    }
    fn undo(&mut self) -> bool {
        self.co.reset();
        let Some(prev) = self.undo.pop() else {
            return false;
        };
        self.redo.push(std::mem::replace(&mut self.text, prev));
        true
    }
    fn redo(&mut self) -> bool {
        self.co.reset();
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(std::mem::replace(&mut self.text, next));
        true
    }
    fn text(&self) -> String {
        self.text.clone()
    }
    fn entries(&self) -> usize {
        self.undo.len() + self.redo.len()
    }
    fn history_bytes(&self) -> usize {
        self.undo
            .iter()
            .chain(&self.redo)
            .map(|s| size_of::<String>() + s.len())
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_entry_is_a_whole_copy_of_the_document() {
        let mut ed = MementoEditor::new("hello world");
        ed.edit(&Op::Delete { pos: 0, len: 6 });
        assert_eq!(ed.text(), "world");
        assert_eq!(
            ed.history_bytes(),
            size_of::<String>() + "hello world".len()
        );
        assert!(ed.undo());
        assert_eq!(ed.text(), "hello world");
    }
}

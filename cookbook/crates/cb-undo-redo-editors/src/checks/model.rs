//! The model, the oracle every design is checked against: every state on the current line of history, and a cursor.

use crate::ops::{Coalescer, Op, apply_op};

/// every state ever reached on the current line of history, and where we are. Obviously correct, wasteful.
pub(crate) struct Model {
    states: Vec<String>,
    cur: usize,
    co: Coalescer,
}

impl Model {
    pub(crate) fn new(initial: &str) -> Model {
        Model {
            states: vec![initial.to_owned()],
            cur: 0,
            co: Coalescer::default(),
        }
    }
    pub(crate) fn text(&self) -> &str {
        &self.states[self.cur]
    }
    pub(crate) fn edit(&mut self, op: &Op) {
        let mut next = self.text().to_owned();
        apply_op(&mut next, op);
        if self.co.merges(op) {
            self.states[self.cur] = next; // joins the burst: the state before the burst stays at cur-1
        } else {
            self.states.truncate(self.cur + 1); // a new edit kills the redo line
            self.states.push(next);
            self.cur += 1;
        }
    }
    pub(crate) fn undo(&mut self) -> bool {
        self.co.reset();
        if self.cur == 0 {
            return false;
        }
        self.cur -= 1;
        true
    }
    pub(crate) fn redo(&mut self) -> bool {
        self.co.reset();
        if self.cur + 1 >= self.states.len() {
            return false;
        }
        self.cur += 1;
        true
    }
}

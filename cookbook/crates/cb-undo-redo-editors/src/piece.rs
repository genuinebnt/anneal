//! Design (d), the piece table: the original text and an append-only add buffer never change, and the document is a
//! list of pieces pointing into them. Undo restores an older piece list.

use crate::ops::{Coalescer, Editor, Op};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Piece {
    add: bool, // which buffer
    start: usize,
    len: usize,
}

pub(crate) struct PieceEditor {
    orig: String, // immutable
    add: String,  // append-only: old piece lists stay valid forever
    pieces: Vec<Piece>,
    undo: Vec<Vec<Piece>>,
    redo: Vec<Vec<Piece>>,
    co: Coalescer,
}

impl PieceEditor {
    pub(crate) fn new(initial: &str) -> Self {
        let pieces = if initial.is_empty() {
            vec![]
        } else {
            vec![Piece {
                add: false,
                start: 0,
                len: initial.len(),
            }]
        };
        PieceEditor {
            orig: initial.into(),
            add: String::new(),
            pieces,
            undo: vec![],
            redo: vec![],
            co: Coalescer::default(),
        }
    }

    fn insert(&mut self, pos: usize, text: &str) {
        let start = self.add.len();
        self.add.push_str(text);
        let new = Piece {
            add: true,
            start,
            len: text.len(),
        };
        let mut out = Vec::with_capacity(self.pieces.len() + 2);
        let mut at = 0;
        let mut placed = false;
        for &p in &self.pieces {
            if !placed && pos < at + p.len {
                let cut = pos - at; // split this piece around the insertion point
                if cut > 0 {
                    out.push(Piece { len: cut, ..p });
                }
                out.push(new);
                out.push(Piece {
                    start: p.start + cut,
                    len: p.len - cut,
                    ..p
                });
                placed = true;
            } else {
                out.push(p);
            }
            at += p.len;
        }
        if !placed {
            out.push(new);
        }
        self.pieces = out;
    }

    fn delete(&mut self, pos: usize, len: usize) {
        let (end, mut at) = (pos + len, 0);
        let mut out = Vec::with_capacity(self.pieces.len() + 1);
        for &p in &self.pieces {
            let (a, b) = (at, at + p.len);
            at = b;
            if a < pos {
                out.push(Piece {
                    len: (pos.min(b)) - a,
                    ..p
                }); // left remainder
            }
            if b > end {
                let from = end.max(a);
                out.push(Piece {
                    start: p.start + (from - a),
                    len: b - from,
                    ..p
                }); // right remainder
            }
        }
        self.pieces = out;
    }
}

impl Editor for PieceEditor {
    fn name(&self) -> &'static str {
        "piece table"
    }
    fn edit(&mut self, op: &Op) {
        if !self.co.merges(op) {
            self.undo.push(self.pieces.clone()); // O(pieces), but never touches the text buffers
        }
        self.redo.clear();
        match op {
            Op::Insert { pos, text } => self.insert(*pos, text),
            Op::Delete { pos, len } => self.delete(*pos, *len),
        }
    }
    fn undo(&mut self) -> bool {
        self.co.reset();
        let Some(prev) = self.undo.pop() else {
            return false;
        };
        self.redo.push(std::mem::replace(&mut self.pieces, prev));
        true
    }
    fn redo(&mut self) -> bool {
        self.co.reset();
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(std::mem::replace(&mut self.pieces, next));
        true
    }
    fn text(&self) -> String {
        let mut s = String::new();
        for p in &self.pieces {
            let buf = if p.add { &self.add } else { &self.orig };
            s.push_str(&buf[p.start..p.start + p.len]);
        }
        s
    }
    fn entries(&self) -> usize {
        self.undo.len() + self.redo.len()
    }
    fn history_bytes(&self) -> usize {
        let lists: usize = self
            .undo
            .iter()
            .chain(&self.redo)
            .map(|l| size_of::<Vec<Piece>>() + l.len() * size_of::<Piece>())
            .sum();
        lists + self.add.len() // the append-only buffer is part of what history costs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_only_append_to_the_add_buffer_and_never_touch_the_original() {
        let mut ed = PieceEditor::new("the fox");
        ed.edit(&Op::Insert {
            pos: 4,
            text: "quick ".into(),
        });
        ed.edit(&Op::Delete { pos: 0, len: 4 });
        assert_eq!(ed.text(), "quick fox");
        assert_eq!(ed.orig, "the fox");
        assert_eq!(ed.add, "quick ");
        assert!(ed.undo() && ed.undo());
        assert_eq!(ed.text(), "the fox");
        assert_eq!(
            ed.add, "quick ",
            "undo restores a piece list; the add buffer keeps its text"
        );
    }
}

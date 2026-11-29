//! What every design shares: an edit (`Op`), its inverse, the typing-burst rule (`Coalescer`) and the `Editor` trait
//! all five designs implement.

/// all text is ASCII, so byte positions are character positions
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Op {
    Insert { pos: usize, text: String },
    Delete { pos: usize, len: usize },
}

#[derive(Clone, Debug)]
pub(crate) enum Action {
    Edit(Op),
    Undo,
    Redo,
    Probe, // undo immediately followed by redo: must be the identity
}

pub(crate) fn apply_op(text: &mut String, op: &Op) {
    match op {
        Op::Insert { pos, text: t } => text.insert_str(*pos, t),
        Op::Delete { pos, len } => text.replace_range(*pos..*pos + *len, ""),
    }
}

/// the op that cancels `op` when applied to the document AFTER it (needs the pre-edit text to restore deleted characters)
pub(crate) fn inverse(before: &str, op: &Op) -> Op {
    match op {
        Op::Insert { pos, text } => Op::Delete {
            pos: *pos,
            len: text.len(),
        },
        Op::Delete { pos, len } => Op::Insert {
            pos: *pos,
            text: before[*pos..*pos + *len].to_owned(),
        },
    }
}

/// Decides whether an edit continues the current typing burst. Every design shares this rule so they stay comparable.
#[derive(Default, Clone)]
pub(crate) struct Coalescer {
    open: Option<(usize, usize)>, // (position where the next typed char must land, burst length)
}

const BURST_LIMIT: usize = 16;

impl Coalescer {
    pub(crate) fn merges(&mut self, op: &Op) -> bool {
        match op {
            Op::Insert { pos, text } => {
                if let Some((end, total)) = self.open
                    && *pos == end
                    && total + text.len() <= BURST_LIMIT
                {
                    self.open = Some((end + text.len(), total + text.len()));
                    return true;
                }
                self.open = Some((pos + text.len(), text.len()));
                false
            }
            Op::Delete { .. } => {
                self.open = None;
                false
            }
        }
    }
    pub(crate) fn reset(&mut self) {
        self.open = None;
    }
}

pub(crate) trait Editor {
    fn name(&self) -> &'static str;
    fn edit(&mut self, op: &Op);
    fn undo(&mut self) -> bool;
    fn redo(&mut self) -> bool;
    fn text(&self) -> String;
    fn entries(&self) -> usize;
    fn history_bytes(&self) -> usize;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ins(pos: usize, text: &str) -> Op {
        Op::Insert {
            pos,
            text: text.into(),
        }
    }

    #[test]
    fn an_inverse_undoes_its_edit() {
        for op in [ins(3, "XY"), Op::Delete { pos: 1, len: 3 }] {
            let before = "abcdef".to_string();
            let mut text = before.clone();
            apply_op(&mut text, &op);
            apply_op(&mut text, &inverse(&before, &op));
            assert_eq!(text, before, "{op:?}");
        }
    }

    #[test]
    fn a_burst_ends_at_the_limit_a_jump_or_a_delete() {
        let mut co = Coalescer::default();
        assert!(!co.merges(&ins(0, "a")), "the first insert opens a burst");
        for i in 1..BURST_LIMIT {
            assert!(co.merges(&ins(i, "a")), "adjacent typing joins the burst");
        }
        assert!(
            !co.merges(&ins(BURST_LIMIT, "a")),
            "the 17th char starts a new burst"
        );
        assert!(!co.merges(&ins(0, "b")), "a jump starts a new burst");
        assert!(
            !co.merges(&Op::Delete { pos: 0, len: 1 }),
            "a delete is never merged"
        );
        co.merges(&ins(0, "c"));
        co.reset();
        assert!(!co.merges(&ins(1, "d")), "undo or redo ends the burst");
    }
}

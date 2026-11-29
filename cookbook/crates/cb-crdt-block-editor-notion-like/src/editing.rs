//! The local editing API for text: insert, delete, marks with the Peritext expand rules, and split (Enter) and merge
//! (Backspace) as composites of ordinary ops.

use std::collections::BTreeMap;

use crate::doc::{Body, Op};
use crate::model::{Gap, Id, Kind, MarkKind, MarkSpec, ROOT, expands};
use crate::replica::Replica;
use crate::tree::Parent;

impl Replica {
    // ---- text
    pub(crate) fn insert_text(&mut self, block: Id, idx: usize, s: &str) -> Vec<Op> {
        let mut ops = vec![];
        for (k, ch) in s.chars().enumerate() {
            // reading must not create the block entry: state may only change through ops, or replicas differ
            let (parent, side) = self
                .doc
                .blocks
                .get(&block)
                .map_or((ROOT, 1), |b| b.text.place(idx + k));
            ops.push(
                self.emit(Body::Ins {
                    block,
                    ch,
                    parent,
                    side,
                })
                .0,
            );
        }
        ops
    }
    pub(crate) fn delete_text(&mut self, block: Id, idx: usize, len: usize) -> Vec<Op> {
        let ids: Vec<Id> = self
            .doc
            .blocks
            .get(&block)
            .map(|b| b.text.visible())
            .unwrap_or_default()
            .into_iter()
            .skip(idx)
            .take(len)
            .collect();
        ids.into_iter()
            .map(|target| self.emit(Body::Del { block, target }).0)
            .collect()
    }
    pub(crate) fn text_len(&self, block: Id) -> usize {
        self.doc
            .blocks
            .get(&block)
            .map_or(0, |b| b.text.visible().len())
    }
    /// Apply or remove a mark over visible chars [i, j) using the expand rules for `kind`.
    pub(crate) fn mark(
        &mut self,
        block: Id,
        i: usize,
        j: usize,
        kind: MarkKind,
        value: Option<&str>,
        remove: bool,
    ) -> Option<Op> {
        let vis = self.doc.blocks.get(&block)?.text.visible();
        if i >= j || j > vis.len() {
            return None;
        }
        let grow_end = expands(kind);
        let start = if grow_end && i == 0 {
            Gap {
                id: None,
                after: true,
            }
        } else {
            Gap {
                id: Some(vis[i]),
                after: false,
            }
        };
        let end = if grow_end {
            Gap {
                id: vis.get(j).copied(),
                after: false,
            }
        } else {
            Gap {
                id: Some(vis[j - 1]),
                after: true,
            }
        };
        Some(
            self.emit(Body::Mark {
                block,
                spec: MarkSpec {
                    start,
                    end,
                    kind,
                    value: value.map(String::from),
                    remove,
                },
            })
            .0,
        )
    }
    // ---- split / merge (composites of ordinary ops)
    /// Text edits have no inverse here, so undoing only the structural half of a split or merge would hide or duplicate text. Forget both stacks.
    fn undo_barrier(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
    pub(crate) fn split(&mut self, block: Id, at: usize) -> Vec<Op> {
        let Some(&(parent, _)) = self.doc.mv.tree.get(&block) else {
            return vec![];
        };
        let chars = self
            .doc
            .blocks
            .get(&block)
            .map(|b| self.doc.char_marks(b))
            .unwrap_or_default();
        if at > chars.len() {
            return vec![];
        }
        let idx = self
            .doc
            .mv
            .children(parent)
            .iter()
            .position(|c| *c == block)
            .unwrap_or(0)
            + 1;
        let kind = self.doc.kind(block);
        let (mut ops, nb) = self.new_block(
            parent,
            idx,
            if matches!(kind, Kind::Divider | Kind::Code) {
                Kind::Paragraph
            } else {
                kind
            },
        );
        ops.extend(self.copy_with_marks(&chars[at..], nb, 0));
        ops.extend(self.delete_text(block, at, chars.len() - at));
        self.undo_barrier();
        ops
    }
    fn copy_with_marks(
        &mut self,
        chars: &[(char, BTreeMap<MarkKind, String>)],
        dst: Id,
        at: usize,
    ) -> Vec<Op> {
        let text: String = chars.iter().map(|c| c.0).collect();
        let mut ops = self.insert_text(dst, at, &text);
        for kind in [
            MarkKind::Link,
            MarkKind::Bold,
            MarkKind::Italic,
            MarkKind::Code,
        ] {
            let mut i = 0;
            while i < chars.len() {
                if let Some(v) = chars[i].1.get(&kind) {
                    let mut j = i;
                    while j < chars.len() && chars[j].1.get(&kind) == Some(v) {
                        j += 1;
                    }
                    ops.extend(self.mark(dst, at + i, at + j, kind, Some(v), false));
                    i = j;
                } else {
                    i += 1;
                }
            }
        }
        ops
    }
    pub(crate) fn merge_into_prev(&mut self, block: Id) -> Vec<Op> {
        let Some(&(parent, _)) = self.doc.mv.tree.get(&block) else {
            return vec![];
        };
        let sibs = self.doc.mv.children(parent);
        let Some(pos) = sibs.iter().position(|c| *c == block) else {
            return vec![];
        };
        if pos == 0 {
            return vec![];
        }
        let prev = sibs[pos - 1];
        let chars = self
            .doc
            .blocks
            .get(&block)
            .map(|b| self.doc.char_marks(b))
            .unwrap_or_default();
        let at = self.text_len(prev);
        let mut ops = self.copy_with_marks(&chars, prev, at);
        // nested blocks survive a Backspace: move them under `prev`, after its own children, before the emptied block is trashed
        for child in self.doc.mv.children(Parent::Block(block)) {
            let n = self.doc.mv.children(Parent::Block(prev)).len();
            ops.push(self.move_block(child, Parent::Block(prev), n));
        }
        ops.push(self.delete_block(block));
        self.undo_barrier();
        ops
    }
}

#[cfg(test)]
mod tests {
    use crate::model::{Kind, MarkKind};
    use crate::replica::Replica;
    use crate::tree::Parent;

    #[test]
    fn enter_splits_a_block_and_keeps_the_marks_of_the_tail() {
        let mut r = Replica::new(1);
        let (_, b) = r.new_block(Parent::Root, 0, Kind::Bullet);
        r.insert_text(b, 0, "milk eggs");
        r.mark(b, 5, 9, MarkKind::Code, None, false);
        r.split(b, 5);
        assert_eq!(r.doc.render_md(), "- milk \n- `eggs`\n");
    }

    #[test]
    fn bold_grows_when_typing_at_its_end_but_a_link_does_not() {
        let mut r = Replica::new(1);
        let (_, b) = r.new_block(Parent::Root, 0, Kind::Paragraph);
        r.insert_text(b, 0, "ab cd");
        r.mark(b, 0, 2, MarkKind::Bold, None, false);
        r.mark(b, 3, 5, MarkKind::Link, Some("u"), false);
        r.insert_text(b, 2, "!");
        r.insert_text(b, 6, "?");
        assert_eq!(r.doc.render_md(), "**ab!** [cd](u)?\n");
    }

    #[test]
    fn backspace_at_the_start_merges_into_the_previous_block() {
        let mut r = Replica::new(1);
        let (_, a) = r.new_block(Parent::Root, 0, Kind::Paragraph);
        r.insert_text(a, 0, "one");
        let (_, b) = r.new_block(Parent::Root, 1, Kind::Paragraph);
        r.insert_text(b, 0, "two");
        assert!(
            r.merge_into_prev(a).is_empty(),
            "the first block has nothing before it"
        );
        r.merge_into_prev(b);
        assert_eq!(r.doc.render_md(), "onetwo\n");
        assert_eq!(r.doc.mv.children(Parent::Trash), vec![b]);
    }
}

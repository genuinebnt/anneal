//! The document: blocks with a kind, attributes, text and marks, the operations that change them, and how each one is
//! applied. Marks are resolved per character: for each mark kind, the newest op that covers the character wins.

use std::collections::BTreeMap;

use crate::model::{Gap, Id, Kind, Lww, MarkKind, MarkSpec, Stamp, Vv};
use crate::text::{CNode, Text};
use crate::tree::{Key, MoveOp, MoveState, Parent};

#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Block {
    kind: Lww<Kind>,
    attrs: BTreeMap<String, Lww<String>>,
    pub(crate) text: Text,
    marks: Vec<(Stamp, MarkSpec)>,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Doc {
    pub(crate) blocks: BTreeMap<Id, Block>,
    pub(crate) mv: MoveState,
}
#[derive(Clone, Debug)]
pub(crate) enum Body {
    Move {
        child: Id,
        parent: Parent,
        key: Key,
    },
    Ins {
        block: Id,
        ch: char,
        parent: Id,
        side: u8,
    }, // the char id is the op's dot
    Del {
        block: Id,
        target: Id,
    },
    Mark {
        block: Id,
        spec: MarkSpec,
    },
    SetKind {
        block: Id,
        kind: Kind,
    },
    SetAttr {
        block: Id,
        name: String,
        val: String,
    },
}
#[derive(Clone, Debug)]
pub(crate) struct Op {
    pub(crate) dot: Id,
    pub(crate) deps: Vv,
    pub(crate) lam: u64,
    pub(crate) body: Body,
}
impl Doc {
    pub(crate) fn apply(&mut self, op: &Op) {
        let stamp: Stamp = (op.lam, op.dot.0);
        match &op.body {
            Body::Move { child, parent, key } => self.mv.integrate(MoveOp {
                stamp,
                child: *child,
                parent: *parent,
                key: key.clone(),
            }),
            Body::Ins {
                block,
                ch,
                parent,
                side,
            } => self.blocks.entry(*block).or_default().text.integrate(
                op.dot,
                CNode {
                    parent: *parent,
                    side: *side,
                    ch: *ch,
                    del: false,
                },
            ),
            Body::Del { block, target } => {
                if let Some(n) = self
                    .blocks
                    .entry(*block)
                    .or_default()
                    .text
                    .nodes
                    .get_mut(target)
                {
                    n.del = true;
                }
            }
            Body::Mark { block, spec } => {
                let b = self.blocks.entry(*block).or_default();
                if !b.marks.iter().any(|m| m.0 == stamp) {
                    b.marks.push((stamp, spec.clone()));
                    b.marks.sort_by_key(|m| m.0);
                }
            }
            Body::SetKind { block, kind } => {
                self.blocks.entry(*block).or_default().kind.set(stamp, kind)
            }
            Body::SetAttr { block, name, val } => self
                .blocks
                .entry(*block)
                .or_default()
                .attrs
                .entry(name.clone())
                .or_default()
                .set(stamp, val),
        }
    }
    pub(crate) fn is_live(&self, id: Id) -> bool {
        let mut cur = id;
        for _ in 0..=self.mv.tree.len() {
            match self.mv.tree.get(&cur) {
                Some((Parent::Root, _)) => return true,
                Some((Parent::Block(p), _)) => cur = *p,
                _ => return false,
            }
        }
        false
    }
    fn gap_index(&self, order: &[Id], g: Gap, is_start: bool) -> usize {
        match g.id {
            None => {
                if is_start {
                    0
                } else {
                    order.len()
                }
            }
            Some(id) => {
                let p = order
                    .iter()
                    .position(|x| *x == id)
                    .expect("anchor char must exist (causal delivery)");
                p + g.after as usize
            }
        }
    }
    /// Effective marks per visible char: for each kind the newest-stamped mark op that covers the char decides (add or remove).
    pub(crate) fn char_marks(&self, b: &Block) -> Vec<(char, BTreeMap<MarkKind, String>)> {
        let order = b.text.full_order();
        let mut eff: Vec<BTreeMap<MarkKind, (Stamp, Option<String>)>> =
            vec![BTreeMap::new(); order.len()];
        for (stamp, m) in &b.marks {
            let (s, e) = (
                self.gap_index(&order, m.start, true),
                self.gap_index(&order, m.end, false),
            );
            for slot in eff.iter_mut().take(e).skip(s) {
                let cur = slot.get(&m.kind).map(|x| x.0);
                if cur.is_none_or(|c| *stamp > c) {
                    slot.insert(
                        m.kind,
                        (
                            *stamp,
                            if m.remove {
                                None
                            } else {
                                Some(m.value.clone().unwrap_or_default())
                            },
                        ),
                    );
                }
            }
        }
        order
            .iter()
            .zip(eff)
            .filter(|(id, _)| !b.text.nodes[id].del)
            .map(|(id, e)| {
                (
                    b.text.nodes[id].ch,
                    e.into_iter()
                        .filter_map(|(k, (_, v))| v.map(|v| (k, v)))
                        .collect(),
                )
            })
            .collect()
    }
    /// Maximal runs of chars with identical marks.
    pub(crate) fn spans(&self, id: Id) -> Vec<(String, BTreeMap<MarkKind, String>)> {
        let Some(b) = self.blocks.get(&id) else {
            return vec![];
        };
        let mut out: Vec<(String, BTreeMap<MarkKind, String>)> = vec![];
        for (ch, m) in self.char_marks(b) {
            match out.last_mut() {
                Some(l) if l.1 == m => l.0.push(ch),
                _ => out.push((ch.to_string(), m)),
            }
        }
        out
    }
    pub(crate) fn kind(&self, id: Id) -> Kind {
        self.blocks.get(&id).map_or(Kind::Paragraph, |b| b.kind.val)
    }
    pub(crate) fn attr(&self, id: Id, name: &str) -> Option<&str> {
        self.blocks
            .get(&id)?
            .attrs
            .get(name)
            .map(|a| a.val.as_str())
    }
}

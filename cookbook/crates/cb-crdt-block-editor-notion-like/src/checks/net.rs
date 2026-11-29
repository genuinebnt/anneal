//! The simulated network: replicas, a queue that reorders and duplicates ops, optional partitions, and a random editor.

use crate::doc::Op;
use crate::model::{Id, Kind, MarkKind};
use crate::replica::Replica;
use crate::tree::Parent;

pub(crate) struct Rng(u64);
impl Rng {
    pub(crate) fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next() >> 11) as usize % n.max(1)
    }
    pub(crate) fn chance(&mut self, pct: usize) -> bool {
        self.below(100) < pct
    }
}

pub(crate) struct Net {
    pub(crate) reps: Vec<Replica>,
    queue: Vec<(usize, Op)>,
    pub(crate) side: Option<Vec<bool>>,
    pub(crate) rng: Rng,
}
impl Net {
    pub(crate) fn new(n: usize, seed: u64) -> Net {
        Net {
            reps: (1..=n as u32).map(Replica::new).collect(),
            queue: vec![],
            side: None,
            rng: Rng::new(seed),
        }
    }
    pub(crate) fn broadcast(&mut self, from: usize, ops: Vec<Op>) {
        for op in ops {
            for to in (0..self.reps.len()).filter(|t| *t != from) {
                self.queue.push((to, op.clone()));
                if self.rng.chance(12) {
                    self.queue.push((to, op.clone())); // duplicate
                }
            }
        }
    }
    pub(crate) fn deliver_one(&mut self) {
        let ok: Vec<usize> = (0..self.queue.len())
            .filter(|i| {
                self.side
                    .as_ref()
                    .is_none_or(|s| s[self.queue[*i].0] == s[self.queue[*i].1.dot.0 as usize - 1])
            })
            .collect();
        if ok.is_empty() {
            return;
        }
        let i = ok[self.rng.below(ok.len())];
        let (to, op) = self.queue.swap_remove(i);
        self.reps[to].receive(&op);
    }
    pub(crate) fn flush(&mut self) {
        self.side = None;
        while !self.queue.is_empty() {
            let i = self.rng.below(self.queue.len());
            let (to, op) = self.queue.swap_remove(i);
            self.reps[to].receive(&op);
        }
    }
    pub(crate) fn random_action(&mut self, a: usize) {
        let rng = &mut self.rng;
        let r = &mut self.reps[a];
        let live: Vec<Id> = r
            .doc
            .mv
            .tree
            .keys()
            .copied()
            .filter(|b| r.doc.is_live(*b))
            .collect();
        let kinds = [
            Kind::Paragraph,
            Kind::Heading(1),
            Kind::Heading(2),
            Kind::Bullet,
            Kind::Numbered,
            Kind::Todo,
            Kind::Quote,
            Kind::Code,
            Kind::Divider,
        ];
        let pick = |rng: &mut Rng| live[rng.below(live.len())];
        let ops = if live.is_empty() || rng.chance(14) {
            let parent = if live.is_empty() || rng.chance(50) {
                Parent::Root
            } else {
                Parent::Block(pick(rng))
            };
            let n = r.doc.mv.children(parent).len();
            r.new_block(parent, rng.below(n + 1), kinds[rng.below(kinds.len())])
                .0
        } else {
            let b = pick(rng);
            match rng.below(100) {
                0..=9 => {
                    let parent = if rng.chance(30) {
                        Parent::Root
                    } else {
                        Parent::Block(pick(rng))
                    }; // may target a descendant: a cycle attempt
                    let n = r.doc.mv.children(parent).len();
                    vec![r.move_block(b, parent, rng.below(n + 1))]
                }
                10..=13 => vec![r.delete_block(b)],
                14..=18 => vec![r.set_kind(b, kinds[rng.below(kinds.len())])],
                19..=21 => {
                    vec![r.set_attr(b, "checked", if rng.chance(50) { "true" } else { "false" })]
                }
                22..=56 => {
                    let n = r.text_len(b);
                    let s = ["ab", "x", "hello ", "ç"][rng.below(4)];
                    r.insert_text(b, rng.below(n + 1), s)
                }
                57..=66 => {
                    let n = r.text_len(b);
                    if n == 0 {
                        vec![]
                    } else {
                        let i = rng.below(n);
                        r.delete_text(b, i, 1 + rng.below((n - i).min(3)))
                    }
                }
                67..=82 => {
                    let n = r.text_len(b);
                    if n < 2 {
                        vec![]
                    } else {
                        let (i, j) = (rng.below(n - 1), 0);
                        let j = (i + 1 + rng.below(n - i - 1 + j)).min(n);
                        let kind = [
                            MarkKind::Bold,
                            MarkKind::Italic,
                            MarkKind::Link,
                            MarkKind::Code,
                        ][rng.below(4)];
                        r.mark(b, i, j, kind, Some("u"), rng.chance(30))
                            .into_iter()
                            .collect()
                    }
                }
                83..=89 => {
                    let n = r.text_len(b);
                    let at = rng.below(n + 1);
                    r.split(b, at)
                }
                90..=93 => r.merge_into_prev(b),
                94..=96 => r.undo_block_op(),
                _ => r.redo_block_op(),
            }
        };
        self.broadcast(a, ops);
    }
}

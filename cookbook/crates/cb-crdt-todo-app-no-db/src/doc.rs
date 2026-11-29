//! The todo document: items, the list order and the PN-counter of completion events. The ops that change it, how each
//! applies, the state merge, the rendered view, and the snapshot encoding of the whole document.

use std::collections::{BTreeMap, BTreeSet};

use crate::codec::{R, W};
use crate::ids::{Id, Rep, Res, Vv};
use crate::registers::{Hlc, Item, Lww, Policy};
use crate::seq::Seq;

#[derive(Clone, Debug)]
pub(crate) enum Body<N> {
    Create {
        node: N,
        title: String,
        hlc: Hlc,
    },
    Title {
        item: Id,
        val: String,
        hlc: Hlc,
    },
    Due {
        item: Id,
        val: Option<u64>,
        hlc: Hlc,
    },
    Done {
        item: Id,
        val: bool,
        observed: Vec<Id>,
        delta: i8,
    },
    Delete {
        item: Id,
        observed: Vec<Id>,
    },
    Purge {
        item: Id,
    },
}
#[derive(Clone, Debug)]
pub(crate) struct Op<N> {
    pub(crate) dot: Id,
    pub(crate) deps: Vv,
    pub(crate) body: Body<N>,
}
pub(crate) fn hlc_of<N>(b: &Body<N>) -> Option<Hlc> {
    match b {
        Body::Create { hlc, .. } | Body::Title { hlc, .. } | Body::Due { hlc, .. } => Some(*hlc),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Doc<L: Seq> {
    pub(crate) items: BTreeMap<Id, Item>,
    pub(crate) list: L,
    plus: BTreeMap<Rep, u64>, // PN-counter halves: per-replica slots, merge = max
    minus: BTreeMap<Rep, u64>,
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    pub(crate) id: Id,
    pub(crate) title: String,
    pub(crate) done: bool,
    due: Option<u64>,
}
impl<L: Seq> Doc<L> {
    pub(crate) fn apply(&mut self, op: &Op<L::Node>) {
        let dot = op.dot;
        match &op.body {
            Body::Create { node, title, hlc } => {
                self.list.integrate(node);
                let it = self.items.entry(dot).or_default();
                it.title.set(*hlc, title);
                it.tags.insert(dot);
            }
            Body::Title { item, val, hlc } => self.edit(*item, dot, |it| it.title.set(*hlc, val)),
            Body::Due { item, val, hlc } => self.edit(*item, dot, |it| it.due.set(*hlc, val)),
            Body::Done {
                item,
                val,
                observed,
                delta,
            } => {
                self.edit(*item, dot, |it| {
                    it.done_rm.extend(observed);
                    it.done.insert(dot, *val);
                });
                match delta.signum() {
                    1 => *self.plus.entry(dot.0).or_default() += 1,
                    -1 => *self.minus.entry(dot.0).or_default() += 1,
                    _ => {}
                }
            }
            Body::Delete { item, observed } => {
                if let Some(it) = self.items.get_mut(item) {
                    it.tags_rm.extend(observed);
                    it.killed_by = Some(it.killed_by.map_or(dot, |d| d.min(dot)));
                }
            }
            Body::Purge { item } => {
                self.list.tombstone(*item, dot);
            }
        }
    }
    /// An edit also ADDS a fresh tag: this is what makes a concurrent edit beat a concurrent delete under add-wins.
    fn edit(&mut self, item: Id, dot: Id, f: impl FnOnce(&mut Item)) {
        if let Some(it) = self.items.get_mut(&item) {
            f(it);
            it.tags.insert(dot);
        }
    }
    pub(crate) fn merge(&mut self, o: &Self) {
        for (id, it) in &o.items {
            self.items.entry(*id).or_default().merge(it);
        }
        for (a, b) in [(&mut self.plus, &o.plus), (&mut self.minus, &o.minus)] {
            for (r, n) in b {
                let e = a.entry(*r).or_default();
                *e = (*e).max(*n);
            }
        }
        self.list.merge(&o.list);
    }
    pub(crate) fn view(&self, p: Policy) -> Vec<Row> {
        self.list
            .visible()
            .iter()
            .filter_map(|id| {
                self.items
                    .get(id)
                    .filter(|it| it.alive(p))
                    .map(|it| (id, it))
            })
            .map(|(id, it)| Row {
                id: *id,
                title: it.title.val.clone(),
                done: it.is_done(),
                due: it.due.val,
            })
            .collect()
    }
    pub(crate) fn completions(&self) -> i64 {
        self.plus.values().sum::<u64>() as i64 - self.minus.values().sum::<u64>() as i64
    }
    pub(crate) fn encode(&self, w: &mut W) {
        w.u(self.items.len() as u64);
        for (id, it) in &self.items {
            w.id(*id);
            w.hlc(it.title.hlc);
            w.s(&it.title.val);
            w.hlc(it.due.hlc);
            w.u(it.due.val.map_or(0, |d| d + 1));
            w.u(it.done.len() as u64);
            for (d, v) in &it.done {
                w.id(*d);
                w.u(*v as u64);
            }
            for set in [&it.done_rm, &it.tags, &it.tags_rm] {
                w.u(set.len() as u64);
                set.iter().for_each(|d| w.id(*d));
            }
            w.opt(it.killed_by);
        }
        for m in [&self.plus, &self.minus] {
            w.u(m.len() as u64);
            for (r, n) in m {
                w.u(*r as u64);
                w.u(*n);
            }
        }
        self.list.encode(w);
    }
    pub(crate) fn decode(r: &mut R) -> Res<Self> {
        let mut d = Doc::<L>::default();
        for _ in 0..r.u()? {
            let id = r.id()?;
            let mut it = Item {
                title: Lww {
                    hlc: r.hlc()?,
                    val: r.s()?,
                },
                ..Item::default()
            };
            let (h, v) = (r.hlc()?, r.u()?);
            it.due = Lww {
                hlc: h,
                val: v.checked_sub(1),
            };
            for _ in 0..r.u()? {
                let (k, v) = (r.id()?, r.u()? == 1);
                it.done.insert(k, v);
            }
            for which in 0..3 {
                let set: BTreeSet<Id> = (0..r.u()?).map(|_| r.id()).collect::<Res<_>>()?;
                match which {
                    0 => it.done_rm = set,
                    1 => it.tags = set,
                    _ => it.tags_rm = set,
                }
            }
            it.killed_by = r.opt()?;
            d.items.insert(id, it);
        }
        for which in 0..2 {
            let m: BTreeMap<Rep, u64> = (0..r.u()?)
                .map(|_| Ok((r.u()? as u32, r.u()?)))
                .collect::<Res<_>>()?;
            if which == 0 { d.plus = m } else { d.minus = m }
        }
        d.list = L::decode(r)?;
        Ok(d)
    }
}

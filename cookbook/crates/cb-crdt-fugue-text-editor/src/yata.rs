//! YATA, the Yjs integrate rule, on a flat `Vec`: O(n), here to compare with Fugue. A node names a left and a right
//! origin, and `Yata::integrate` scans the items between them with the conflict rules of Yjs.

use std::collections::HashSet;

use crate::engine::{Anchor, END, Engine, Id, Op, ROOT, Stick};

#[derive(Clone, Debug)]
struct YItem {
    id: Id,
    lo: Id,
    ro: Id,
    ch: char,
    del: bool,
}
#[derive(Default)]
pub(crate) struct Yata {
    items: Vec<YItem>,
}
impl Yata {
    fn pos(&self, id: Id) -> Option<usize> {
        self.items.iter().position(|x| x.id == id)
    }
    /// The conflict scan of Yjs (`Item.integrate`): walk the items between the two origins and decide where we land among concurrent inserts.
    fn integrate(&mut self, it: YItem) {
        let mut left: isize = if it.lo == ROOT {
            -1
        } else {
            self.pos(it.lo).unwrap() as isize
        };
        let end = if it.ro == END {
            self.items.len()
        } else {
            self.pos(it.ro).unwrap()
        };
        let (mut before, mut confl): (HashSet<Id>, HashSet<Id>) = (HashSet::new(), HashSet::new());
        let mut o = (left + 1) as usize;
        while o < self.items.len() && o != end {
            let other = &self.items[o];
            before.insert(other.id);
            confl.insert(other.id);
            if other.lo == it.lo {
                if other.id.0 < it.id.0 {
                    left = o as isize;
                    confl.clear();
                } else if other.ro == it.ro {
                    break;
                }
            } else if other.lo != ROOT && before.contains(&other.lo) {
                if !confl.contains(&other.lo) {
                    left = o as isize;
                    confl.clear();
                }
            } else {
                break;
            }
            o += 1;
        }
        self.items.insert((left + 1) as usize, it);
    }
}
impl Engine for Yata {
    const NAME: &'static str = "YATA";
    fn has(&self, id: Id) -> bool {
        self.pos(id).is_some()
    }
    fn apply(&mut self, op: &Op) -> bool {
        match op {
            Op::Del { target } => match self.pos(*target) {
                Some(i) => {
                    self.items[i].del = true;
                    true
                }
                None => false,
            },
            Op::Ins { id, a, b, ch, .. } => {
                if self.has(*id) {
                    return true;
                }
                if (*a != ROOT && !self.has(*a)) || (*b != END && !self.has(*b)) {
                    return false;
                }
                self.integrate(YItem {
                    id: *id,
                    lo: *a,
                    ro: *b,
                    ch: *ch,
                    del: false,
                });
                true
            }
        }
    }
    fn local_insert(&mut self, id: Id, idx: usize, ch: char) -> Op {
        let vis: Vec<usize> = (0..self.items.len())
            .filter(|i| !self.items[*i].del)
            .collect();
        let (lo, next) = if idx == 0 {
            (ROOT, 0)
        } else {
            (self.items[vis[idx - 1]].id, vis[idx - 1] + 1)
        };
        let ro = self.items.get(next).map_or(END, |x| x.id);
        let op = Op::Ins {
            id,
            a: lo,
            b: ro,
            side: 1,
            ch,
        };
        assert!(self.apply(&op));
        op
    }
    fn local_delete_id(&mut self, id: Id) -> Option<Op> {
        let i = self.pos(id)?;
        if self.items[i].del {
            return None;
        }
        self.items[i].del = true;
        Some(Op::Del { target: id })
    }
    fn visible_ids(&self) -> Vec<Id> {
        self.items.iter().filter(|x| !x.del).map(|x| x.id).collect()
    }
    fn text(&self) -> String {
        self.items.iter().filter(|x| !x.del).map(|x| x.ch).collect()
    }
    fn chars_at(&self, idx: usize, n: usize) -> Vec<(Id, char)> {
        self.items
            .iter()
            .filter(|x| !x.del)
            .skip(idx)
            .take(n)
            .map(|x| (x.id, x.ch))
            .collect()
    }
    fn index_of(&self, a: &Anchor) -> usize {
        match (a.id, a.stick) {
            (None, Stick::Left) => 0,
            (None, Stick::Right) => self.len(),
            (Some(id), s) => {
                let i = self.pos(id).unwrap();
                let before = self.items[..i].iter().filter(|x| !x.del).count();
                if s == Stick::Left {
                    before + (!self.items[i].del) as usize
                } else {
                    before
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_inserts_converge_in_any_delivery_order() {
        let (mut a, mut b, mut c) = (Yata::default(), Yata::default(), Yata::default());
        let base = a.local_insert((9, 1), 0, '|');
        b.apply(&base);
        c.apply(&base);
        let oa: Vec<Op> = "ab"
            .chars()
            .enumerate()
            .map(|(k, ch)| a.local_insert((1, k as u64 + 1), 1 + k, ch))
            .collect();
        let ob: Vec<Op> = "xy"
            .chars()
            .enumerate()
            .map(|(k, ch)| b.local_insert((2, k as u64 + 1), 1 + k, ch))
            .collect();
        let oc = c.local_insert((3, 1), 1, 'Q');
        for o in ob.iter().chain([&oc]) {
            assert!(a.apply(o));
        }
        for o in [&oc].into_iter().chain(&oa) {
            assert!(b.apply(o));
        }
        for o in oa.iter().chain(&ob) {
            assert!(c.apply(o));
        }
        assert_eq!(a.text(), b.text());
        assert_eq!(b.text(), c.text());
        assert_eq!(a.text().len(), 6);
    }

    #[test]
    fn a_delete_of_an_unknown_id_is_refused() {
        let mut y = Yata::default();
        assert!(!y.apply(&Op::Del { target: (1, 1) }));
        let ins = y.local_insert((1, 1), 0, 'a');
        assert!(y.apply(&ins), "applying an op twice is a no-op");
        assert!(y.apply(&Op::Del { target: (1, 1) }));
        assert_eq!(y.text(), "");
    }
}

//! The records a page is made of. A page is an immutable BASE of sorted entries with a chain of immutable DELTA records
//! prepended on top: `Ins`, `Del` and `Split`. Reading a page means walking its chain from the head down to the base.

use std::marker::PhantomData;

use crate::tree::BwTree;

pub(crate) enum Kind {
    Base(Vec<(u64, u64)>),
    Ins(u64, u64),
    Del(u64),
    Split(u64, u32),
}

/// One immutable record. `level/high/right` always describe the page AS OF this record, so the head alone tells a reader
/// whether a key belongs to this page (`key < high`) or must follow the sibling link.
pub(crate) struct Rec {
    pub(crate) kind: Kind,
    pub(crate) next: *mut Rec,
    pub(crate) level: u8,
    pub(crate) high: u64,
    pub(crate) right: u32,
    pub(crate) len: u32,
    pub(crate) size: u32,
}

struct Chain<'a> {
    cur: *mut Rec,
    _m: PhantomData<&'a Rec>,
}

impl<'a> Iterator for Chain<'a> {
    type Item = &'a Rec;
    fn next(&mut self) -> Option<&'a Rec> {
        if self.cur.is_null() {
            return None;
        }
        // SAFETY: every chain pointer was published through the mapping table and the calling thread is epoch-pinned, so the
        // record cannot have been freed; records are immutable after publication.
        let r = unsafe { &*self.cur };
        self.cur = r.next;
        Some(r)
    }
}
fn chain<'a>(p: *mut Rec) -> Chain<'a> {
    Chain {
        cur: p,
        _m: PhantomData,
    }
}
pub(crate) fn rec<'a>(p: *mut Rec) -> &'a Rec {
    // SAFETY: as for `Chain::next`; `p` is a non-null head loaded from the table while pinned (or owned by this thread).
    unsafe { &*p }
}

impl BwTree {
    pub(crate) fn find_split(h: &Rec) -> Option<(u64, u32)> {
        chain(h as *const Rec as *mut Rec).find_map(|r| {
            if let Kind::Split(s, r) = r.kind {
                Some((s, r))
            } else {
                None
            }
        })
    }
    /// Exact lookup (leaf level).
    pub(crate) fn chain_get(h: &Rec, key: u64) -> Option<u64> {
        for r in chain(h as *const Rec as *mut Rec) {
            match &r.kind {
                Kind::Ins(k, v) if *k == key => return Some(*v),
                Kind::Del(k) if *k == key => return None,
                Kind::Base(v) => return v.binary_search_by_key(&key, |e| e.0).ok().map(|i| v[i].1),
                _ => {}
            }
        }
        None
    }
    /// Routing (inner level): the child of the largest separator <= key, over deltas and base.
    pub(crate) fn floor_child(h: &Rec, key: u64) -> u32 {
        let mut best: Option<(u64, u64)> = None;
        let mut consider = |c: (u64, u64)| {
            if best.is_none_or(|b| c.0 > b.0) {
                best = Some(c);
            }
        };
        for r in chain(h as *const Rec as *mut Rec) {
            match &r.kind {
                Kind::Ins(k, v) if *k <= key => consider((*k, *v)),
                Kind::Base(v) => {
                    let i = v.partition_point(|e| e.0 <= key);
                    if i > 0 {
                        consider(v[i - 1]);
                    }
                }
                _ => {}
            }
        }
        best.expect("inner page always has a separator <= key").1 as u32
    }
    pub(crate) fn has_entry(h: &Rec, sep: u64) -> bool {
        chain(h as *const Rec as *mut Rec).any(|r| match &r.kind {
            Kind::Ins(k, _) => *k == sep,
            Kind::Base(v) => v.binary_search_by_key(&sep, |e| e.0).is_ok(),
            _ => false,
        })
    }
    /// Apply the deltas oldest-first onto the base, then drop everything the page no longer owns (>= high).
    pub(crate) fn materialize(h: &Rec) -> Vec<(u64, u64)> {
        let recs: Vec<&Rec> = chain(h as *const Rec as *mut Rec).collect();
        let mut v = match &recs.last().expect("chain ends in a base").kind {
            Kind::Base(v) => v.clone(),
            _ => unreachable!("chain must end in a base"),
        };
        for r in recs.iter().rev() {
            match &r.kind {
                Kind::Ins(k, val) => match v.binary_search_by_key(k, |e| e.0) {
                    Ok(i) => v[i].1 = *val,
                    Err(i) => v.insert(i, (*k, *val)),
                },
                Kind::Del(k) => {
                    if let Ok(i) = v.binary_search_by_key(k, |e| e.0) {
                        v.remove(i);
                    }
                }
                _ => {}
            }
        }
        v.retain(|e| e.0 < h.high);
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{INF, NIL};

    fn record(kind: Kind, next: *mut Rec, high: u64, len: u32) -> Rec {
        Rec {
            kind,
            next,
            level: 0,
            high,
            right: NIL,
            len,
            size: 0,
        }
    }

    #[test]
    fn the_newest_delta_wins_and_materialize_replays_them_oldest_first() {
        let mut base = record(Kind::Base(vec![(1, 10), (2, 20), (3, 30)]), null(), INF, 1);
        let mut upd = record(Kind::Ins(2, 21), &mut base, INF, 2);
        let mut del = record(Kind::Del(1), &mut upd, INF, 3);
        let head = record(Kind::Ins(9, 90), &mut del, INF, 4);
        assert_eq!(BwTree::chain_get(&head, 2), Some(21));
        assert_eq!(
            BwTree::chain_get(&head, 1),
            None,
            "deleted by a delta above the base"
        );
        assert_eq!(BwTree::chain_get(&head, 3), Some(30), "found in the base");
        assert_eq!(BwTree::materialize(&head), vec![(2, 21), (3, 30), (9, 90)]);
        assert_eq!(chain(&head as *const Rec as *mut Rec).count(), 4);
    }

    #[test]
    fn a_split_delta_bounds_the_page_and_routes_by_the_largest_separator() {
        let mut base = record(Kind::Base(vec![(0, 100), (50, 101)]), null(), INF, 1);
        let mut post = record(Kind::Ins(80, 102), &mut base, INF, 2);
        let split = Rec {
            kind: Kind::Split(70, 7),
            next: &mut post,
            level: 1,
            high: 70,
            right: 7,
            len: 3,
            size: 3,
        };
        assert_eq!(BwTree::find_split(&split), Some((70, 7)));
        assert_eq!(BwTree::floor_child(&base, 49), 100);
        assert_eq!(
            BwTree::floor_child(&post, 85),
            102,
            "the posted entry is a separator too"
        );
        assert!(BwTree::has_entry(&post, 80) && !BwTree::has_entry(&post, 81));
        assert_eq!(
            BwTree::materialize(&split),
            vec![(0, 100), (50, 101)],
            "80 >= high moved right"
        );
    }

    fn null() -> *mut Rec {
        std::ptr::null_mut()
    }
}

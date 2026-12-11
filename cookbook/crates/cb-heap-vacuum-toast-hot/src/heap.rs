//! The heap: slotted pages of tuple versions, indexes, HOT updates, pruning, VACUUM, freezing.

use crate::mvcc::*;
use crate::toast::*;
use std::collections::{BTreeMap, BTreeSet};

pub const PAGE_SIZE: usize = 1024;
const PAGE_HEADER: usize = 24;
const LINE_POINTER: usize = 4;
const TUPLE_HEADER: usize = 24;
/// Transactions older than this many ids behind the oldest snapshot get frozen by VACUUM.
pub const FREEZE_AGE: u64 = 50;

pub type Tid = (usize, usize); // (page, slot)

#[derive(Clone, Debug)]
pub struct Tuple {
    pub xmin: Xid,
    pub xmax: Xid,
    /// The next version of this row. For a HOT chain it is a slot on the same page.
    pub next: Option<Tid>,
    /// Created by a HOT update: no index entry points to it; it is reached through the chain from its root.
    pub heap_only: bool,
    /// Replaced by a HOT update: `next` is on this page and the chain continues.
    pub hot_updated: bool,
    pub frozen: bool,
    pub id: u64,
    pub tag: u64,
    pub counter: u64,
    pub body: Body,
}

impl Tuple {
    fn bytes(&self) -> usize {
        TUPLE_HEADER + 24 + self.body.tuple_bytes()
    }
}

#[derive(Clone, Debug)]
pub enum Slot {
    Unused,
    Normal(Tuple),
    /// The root of a pruned HOT chain: indexes still point here, and it forwards to the first live member.
    Redirect(usize),
    /// A tuple that is dead to everyone. Only its 4-byte pointer remains, because an index entry may still name it; VACUUM
    /// removes those entries and then frees the slot.
    Dead,
}

#[derive(Default, Clone, Debug)]
pub struct Page {
    pub slots: Vec<Slot>,
}

impl Page {
    pub fn used(&self) -> usize {
        PAGE_HEADER
            + self.slots.iter().map(|s| LINE_POINTER + if let Slot::Normal(t) = s { t.bytes() } else { 0 }).sum::<usize>()
    }
    pub fn free(&self) -> usize {
        PAGE_SIZE.saturating_sub(self.used())
    }
    fn place(&mut self, t: Tuple) -> usize {
        if let Some(i) = self.slots.iter().position(|s| matches!(s, Slot::Unused)) {
            self.slots[i] = Slot::Normal(t);
            i
        } else {
            self.slots.push(Slot::Normal(t));
            self.slots.len() - 1
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    NotFound,
    /// Another in-progress transaction has changed this row.
    Conflict,
    Duplicate,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct VacuumStats {
    pub pruned_tuples: usize,
    pub dead_pointers_removed: usize,
    pub index_entries_removed: usize,
    pub frozen: usize,
    pub toast_chunks_removed: usize,
}

#[derive(Debug, Default, Clone)]
pub struct TableStats {
    pub pages: usize,
    pub tuples: usize,
    pub heap_only: usize,
    pub redirects: usize,
    pub dead_pointers: usize,
    pub index_entries: usize,
    pub toast_chunks: usize,
}

pub struct Heap {
    pub pages: Vec<Page>,
    /// Both indexes hold (key, tid) pairs. Entries are added when a root tuple is made and removed only by VACUUM, so an entry
    /// may point at a tuple that is dead or at a version whose column has since changed: a lookup must recheck.
    pub id_index: BTreeSet<(u64, Tid)>,
    pub tag_index: BTreeSet<(u64, Tid)>,
    pub toast: ToastTable,
    pub clog: Clog,
    held: BTreeMap<u64, Xid>,
    next_hold: u64,
    pub hot_updates: u64,
    pub cold_updates: u64,
    pub prunes: u64,
}

impl Default for Heap {
    fn default() -> Self {
        Heap::new()
    }
}

impl Heap {
    pub fn new() -> Heap {
        Heap {
            pages: Vec::new(),
            id_index: BTreeSet::new(),
            tag_index: BTreeSet::new(),
            toast: ToastTable::default(),
            clog: Clog::new(),
            held: BTreeMap::new(),
            next_hold: 0,
            hot_updates: 0,
            cold_updates: 0,
            prunes: 0,
        }
    }

    // ---- transactions and snapshots ------------------------------------------------------------------------------

    pub fn begin(&mut self) -> Xid {
        self.clog.begin()
    }
    pub fn commit(&mut self, x: Xid) {
        self.clog.finish(x, XStatus::Committed);
    }
    pub fn abort(&mut self, x: Xid) {
        self.clog.finish(x, XStatus::Aborted);
    }
    /// A snapshot for one statement of transaction `me` (0 = a reader with no transaction of its own).
    pub fn snapshot(&self, me: Xid) -> Snapshot {
        let active = self.clog.active();
        let xmax = self.clog.next;
        let xmin = active.iter().next().copied().unwrap_or(xmax).min(xmax);
        Snapshot { me, xmax, active, xmin }
    }
    /// A snapshot that stays registered, so VACUUM cannot remove what it can still see (a long-running query).
    pub fn hold(&mut self) -> (u64, Snapshot) {
        let s = self.snapshot(0);
        self.next_hold += 1;
        self.held.insert(self.next_hold, s.xmin);
        (self.next_hold, s)
    }
    pub fn release(&mut self, h: u64) {
        self.held.remove(&h);
    }
    /// The horizon: a deleter older than this is visible to every current and future snapshot.
    pub fn oldest_xmin(&self) -> Xid {
        let held = self.held.values().min().copied().unwrap_or(u64::MAX);
        held.min(self.snapshot(0).xmin)
    }

    fn xid_visible(&self, x: Xid, s: &Snapshot) -> bool {
        x == s.me || (x < s.xmax && !s.active.contains(&x) && self.clog.status(x) == XStatus::Committed)
    }
    fn visible(&self, t: &Tuple, s: &Snapshot) -> bool {
        let created = t.frozen || self.xid_visible(t.xmin, s);
        created && (t.xmax == 0 || !self.xid_visible(t.xmax, s))
    }
    /// Dead to everyone, now and later: its creator aborted, or its deleter committed before every snapshot's horizon.
    fn dead(&self, t: &Tuple, horizon: Xid) -> bool {
        if !t.frozen && self.clog.status(t.xmin) == XStatus::Aborted {
            return true;
        }
        t.xmax != 0 && self.clog.status(t.xmax) == XStatus::Committed && t.xmax < horizon
    }

    // ---- reading -------------------------------------------------------------------------------------------------

    /// Follow a chain from an index entry to the version `s` can see: through a redirect, then along HOT links.
    fn chain_visible(&self, root: Tid, s: &Snapshot) -> Option<Tid> {
        let (p, mut slot) = root;
        let page = self.pages.get(p)?;
        if let Slot::Redirect(to) = page.slots[slot] {
            slot = to;
        }
        loop {
            let Slot::Normal(t) = &page.slots[slot] else { return None };
            if self.visible(t, s) {
                return Some((p, slot));
            }
            if !t.hot_updated {
                return None;
            }
            slot = t.next?.1;
        }
    }
    fn tuple(&self, tid: Tid) -> &Tuple {
        match &self.pages[tid.0].slots[tid.1] {
            Slot::Normal(t) => t,
            other => panic!("{tid:?} is {other:?}, not a tuple"),
        }
    }
    fn tuple_mut(&mut self, tid: Tid) -> &mut Tuple {
        match &mut self.pages[tid.0].slots[tid.1] {
            Slot::Normal(t) => t,
            other => panic!("{tid:?} is {other:?}, not a tuple"),
        }
    }
    fn find(&self, id: u64, s: &Snapshot) -> Option<Tid> {
        self.id_index.range((id, (0, 0))..=(id, (usize::MAX, usize::MAX))).find_map(|(_, tid)| self.chain_visible(*tid, s))
    }

    /// Read a row: (tag, counter, body).
    pub fn get(&self, id: u64, s: &Snapshot) -> Option<(u64, u64, Vec<u8>)> {
        let t = self.tuple(self.find(id, s)?);
        Some((t.tag, t.counter, self.toast.fetch(&t.body)))
    }
    /// A lookup through the secondary index. Entries are not authoritative, so each candidate's current version is rechecked.
    pub fn by_tag(&self, tag: u64, s: &Snapshot) -> Vec<u64> {
        let mut out = BTreeSet::new();
        for (_, tid) in self.tag_index.range((tag, (0, 0))..=(tag, (usize::MAX, usize::MAX))) {
            if let Some(v) = self.chain_visible(*tid, s) {
                let t = self.tuple(v);
                if t.tag == tag {
                    out.insert(t.id);
                }
            }
        }
        out.into_iter().collect()
    }
    pub fn scan(&self, s: &Snapshot) -> Vec<(u64, u64, u64)> {
        let mut out = Vec::new();
        for page in &self.pages {
            for slot in &page.slots {
                if let Slot::Normal(t) = slot
                    && self.visible(t, s) {
                        out.push((t.id, t.tag, t.counter));
                    }
            }
        }
        out.sort();
        out
    }

    // ---- writing -------------------------------------------------------------------------------------------------

    fn page_with_room(&mut self, need: usize) -> usize {
        for (i, p) in self.pages.iter().enumerate().rev() {
            if p.free() >= need + LINE_POINTER {
                return i;
            }
        }
        self.pages.push(Page::default());
        self.pages.len() - 1
    }

    pub fn insert(&mut self, x: Xid, id: u64, tag: u64, counter: u64, body: &[u8]) -> Result<Tid, Error> {
        let s = self.snapshot(x);
        if self.find(id, &s).is_some() {
            return Err(Error::Duplicate);
        }
        let body = self.toast.store(body);
        let t = Tuple { xmin: x, xmax: 0, next: None, heap_only: false, hot_updated: false, frozen: false, id, tag, counter, body };
        let p = self.page_with_room(t.bytes());
        let slot = self.pages[p].place(t);
        self.id_index.insert((id, (p, slot)));
        self.tag_index.insert((tag, (p, slot)));
        Ok((p, slot))
    }

    pub fn delete(&mut self, x: Xid, id: u64) -> Result<(), Error> {
        let s = self.snapshot(x);
        let tid = self.find(id, &s).ok_or(Error::NotFound)?;
        self.claim(tid, x)?;
        self.tuple_mut(tid).xmax = x;
        Ok(())
    }

    /// A tuple whose earlier updater aborted still names that updater's heap-only version. It is dead and nothing else reaches it,
    /// so free it before the tuple gets a new successor.
    fn drop_aborted_successors(&mut self, tid: Tid) {
        let mut cur = self.tuple(tid).clone();
        let mut at = tid;
        while cur.hot_updated {
            let Some(n) = cur.next else { break };
            let next = match &self.pages[n.0].slots[n.1] {
                Slot::Normal(t) => t.clone(),
                _ => break,
            };
            self.pages[n.0].slots[n.1] = Slot::Unused;
            at = n;
            cur = next;
        }
        let _ = at;
        let t = self.tuple_mut(tid);
        t.hot_updated = false;
        t.next = None;
        t.xmax = 0;
    }

    fn claim(&self, tid: Tid, x: Xid) -> Result<(), Error> {
        let t = self.tuple(tid);
        if t.xmax != 0 && t.xmax != x && self.clog.status(t.xmax) != XStatus::Aborted {
            return Err(Error::Conflict);
        }
        Ok(())
    }

    /// Change a row's counter and optionally its tag and body. If the tag (an indexed column) is unchanged and the new version
    /// fits on the same page, the update is HOT: no index entry is added. A changed body does not stop HOT; it is TOASTed
    /// separately, and an unchanged body keeps its old toast pointer, so a big value is not copied by an unrelated update.
    pub fn update(&mut self, x: Xid, id: u64, counter: u64, tag: Option<u64>, body: Option<&[u8]>) -> Result<bool, Error> {
        let s = self.snapshot(x);
        let old = self.find(id, &s).ok_or(Error::NotFound)?;
        self.claim(old, x)?;
        self.drop_aborted_successors(old);
        let o = self.tuple(old).clone();
        let new_body = match body {
            Some(b) => self.toast.store(b),
            None => o.body.clone(),
        };
        let new_tag = tag.unwrap_or(o.tag);
        let mut nt = Tuple { xmin: x, xmax: 0, next: None, heap_only: false, hot_updated: false, frozen: false, id, tag: new_tag, counter, body: new_body };
        let need = nt.bytes() + LINE_POINTER;
        let mut hot = new_tag == o.tag;
        if hot && self.pages[old.0].free() < need {
            self.prune_page(old.0); // opportunistic: make room by removing dead versions before giving up on HOT
            hot = self.pages[old.0].free() >= need;
        }
        if hot {
            nt.heap_only = true;
            let slot = self.pages[old.0].place(nt);
            let ot = self.tuple_mut(old);
            ot.xmax = x;
            ot.hot_updated = true;
            ot.next = Some((old.0, slot));
            self.hot_updates += 1;
        } else {
            let p = self.page_with_room(nt.bytes());
            let slot = self.pages[p].place(nt);
            let ot = self.tuple_mut(old);
            ot.xmax = x;
            ot.next = Some((p, slot));
            self.id_index.insert((id, (p, slot)));
            self.tag_index.insert((new_tag, (p, slot)));
            self.cold_updates += 1;
        }
        Ok(hot)
    }

    // ---- pruning and VACUUM --------------------------------------------------------------------------------------

    /// Remove what is dead on one page without touching any index. Returns the number of tuples removed.
    ///
    /// Each HOT chain is a root (the slot an index points to) followed by heap-only members. The dead prefix of the chain is
    /// removed and the root becomes a Redirect to the first live member, so indexes need no change. A chain with no live member
    /// leaves a Dead stub at the root.
    pub fn prune_page(&mut self, p: usize) -> usize {
        self.prunes += 1;
        let horizon = self.oldest_xmin();
        let n = self.pages[p].slots.len();
        let mut removed = 0;
        for root in 0..n {
            let is_root = match &self.pages[p].slots[root] {
                Slot::Normal(t) => !t.heap_only,
                Slot::Redirect(_) => true,
                _ => false,
            };
            if !is_root {
                continue;
            }
            // Collect the chain: slot numbers in order, root first.
            let mut chain = vec![];
            let mut cur = match &self.pages[p].slots[root] {
                Slot::Redirect(to) => {
                    chain.push(root);
                    *to
                }
                _ => root,
            };
            loop {
                chain.push(cur);
                let Slot::Normal(t) = &self.pages[p].slots[cur] else { break };
                if !t.hot_updated {
                    break;
                }
                match t.next {
                    Some((_, s)) => cur = s,
                    None => break,
                }
            }
            let members: Vec<usize> = chain.iter().copied().filter(|s| matches!(self.pages[p].slots[*s], Slot::Normal(_))).collect();
            let dead_flags: Vec<bool> = members.iter().map(|s| match &self.pages[p].slots[*s] { Slot::Normal(t) => self.dead(t, horizon), _ => false }).collect();
            let first_live = dead_flags.iter().position(|d| !*d);
            let root_is_redirect = matches!(self.pages[p].slots[root], Slot::Redirect(_));
            match first_live {
                None => {
                    // The whole chain is dead: the root keeps a 4-byte Dead stub for the indexes' sake, the rest is free.
                    for m in &members {
                        if *m != root {
                            self.pages[p].slots[*m] = Slot::Unused;
                        }
                        removed += 1;
                    }
                    self.pages[p].slots[root] = Slot::Dead;
                }
                Some(0) => {}
                Some(j) => {
                    // Free the dead prefix. A tuple root becomes the redirect itself; a redirect root is re-pointed.
                    for m in &members[..j] {
                        if *m != root {
                            self.pages[p].slots[*m] = Slot::Unused;
                        }
                        removed += 1;
                    }
                    let _ = root_is_redirect;
                    self.pages[p].slots[root] = Slot::Redirect(members[j]);
                }
            }
            // A dead tail (versions whose creator aborted) hangs off the last live member and is reachable by nobody: free it.
            if let Some(last_live) = dead_flags.iter().rposition(|d| !*d) {
                for m in &members[last_live + 1..] {
                    if *m != root && matches!(self.pages[p].slots[*m], Slot::Normal(_)) {
                        self.pages[p].slots[*m] = Slot::Unused;
                        removed += 1;
                    }
                }
            }
            // A live member whose successor was removed (an aborted tail) no longer has a chain to follow.
            for m in members.iter().copied() {
                if let Slot::Normal(t) = &self.pages[p].slots[m]
                    && t.hot_updated {
                        let nxt = t.next.map(|x| x.1).unwrap_or(usize::MAX);
                        if !matches!(self.pages[p].slots.get(nxt), Some(Slot::Normal(_)))
                            && let Slot::Normal(t) = &mut self.pages[p].slots[m] {
                                t.hot_updated = false;
                                t.next = None;
                            }
                    }
            }
        }
        removed
    }

    /// VACUUM, in Postgres's order: prune every page, remove index entries that point at Dead stubs, free those stubs, freeze old
    /// tuples, and delete toast chunks no live version needs. The order matters: freeing a stub before its index entries are
    /// gone would let the slot be reused and the old entry would then point at an unrelated row.
    pub fn vacuum(&mut self) -> VacuumStats {
        let mut st = VacuumStats::default();
        for p in 0..self.pages.len() {
            st.pruned_tuples += self.prune_page(p);
        }
        let dead: BTreeSet<Tid> = (0..self.pages.len())
            .flat_map(|p| (0..self.pages[p].slots.len()).map(move |s| (p, s)))
            .filter(|(p, s)| matches!(self.pages[*p].slots[*s], Slot::Dead))
            .collect();
        let before = self.id_index.len() + self.tag_index.len();
        self.id_index.retain(|(_, tid)| !dead.contains(tid));
        self.tag_index.retain(|(_, tid)| !dead.contains(tid));
        st.index_entries_removed = before - self.id_index.len() - self.tag_index.len();
        for (p, s) in &dead {
            self.pages[*p].slots[*s] = Slot::Unused;
        }
        st.dead_pointers_removed = dead.len();
        // Freeze: a tuple whose creator is old enough no longer needs the commit log to be seen as committed.
        let horizon = self.oldest_xmin();
        let clog_status: Vec<(Xid, XStatus)> = vec![];
        let _ = clog_status;
        for p in 0..self.pages.len() {
            for s in 0..self.pages[p].slots.len() {
                let freeze = match &self.pages[p].slots[s] {
                    Slot::Normal(t) => !t.frozen && t.xmax == 0 && t.xmin + FREEZE_AGE < horizon && self.clog.status(t.xmin) == XStatus::Committed,
                    _ => false,
                };
                if freeze {
                    self.tuple_mut((p, s)).frozen = true;
                    st.frozen += 1;
                }
            }
        }
        let live: BTreeSet<u64> = self
            .pages
            .iter()
            .flat_map(|p| p.slots.iter())
            .filter_map(|s| if let Slot::Normal(t) = s { if let Body::Toast { id, .. } = t.body { Some(id) } else { None } } else { None })
            .collect();
        st.toast_chunks_removed = self.toast.retain(&live);
        st
    }

    // ---- inspection ----------------------------------------------------------------------------------------------

    pub fn stats(&self) -> TableStats {
        let mut t = TableStats { pages: self.pages.len(), index_entries: self.id_index.len() + self.tag_index.len(), toast_chunks: self.toast.chunk_count(), ..Default::default() };
        for p in &self.pages {
            for s in &p.slots {
                match s {
                    Slot::Normal(x) => {
                        t.tuples += 1;
                        t.heap_only += x.heap_only as usize;
                    }
                    Slot::Redirect(_) => t.redirects += 1,
                    Slot::Dead => t.dead_pointers += 1,
                    Slot::Unused => {}
                }
            }
        }
        t
    }

    /// Structural invariants: pages fit, no index entry names an unused slot, every redirect points at a tuple, every HOT link
    /// stays on its page, and every heap-only tuple is reachable from some root.
    pub fn check(&self) -> Result<(), String> {
        for (i, p) in self.pages.iter().enumerate() {
            if p.used() > PAGE_SIZE {
                return Err(format!("page {i} overflows: {} > {PAGE_SIZE}", p.used()));
            }
            for (j, s) in p.slots.iter().enumerate() {
                match s {
                    Slot::Redirect(to) if !matches!(p.slots.get(*to), Some(Slot::Normal(_))) => return Err(format!("redirect {i}/{j} points at {to}, not a tuple")),
                    Slot::Normal(t) if t.hot_updated && t.next.is_none_or(|n| n.0 != i) => return Err(format!("HOT link of {i}/{j} leaves the page")),
                    _ => {}
                }
            }
        }
        for (_, tid) in self.id_index.iter().chain(self.tag_index.iter()) {
            if matches!(self.pages.get(tid.0).and_then(|p| p.slots.get(tid.1)), None | Some(Slot::Unused)) {
                return Err(format!("index entry points at unused slot {tid:?}"));
            }
        }
        let mut reached = BTreeSet::new();
        for (i, p) in self.pages.iter().enumerate() {
            for (j, s) in p.slots.iter().enumerate() {
                let start = match s {
                    Slot::Normal(t) if !t.heap_only => j,
                    Slot::Redirect(to) => *to,
                    _ => continue,
                };
                let mut cur = start;
                while let Slot::Normal(t) = &p.slots[cur] {
                    reached.insert((i, cur));
                    if !t.hot_updated {
                        break;
                    }
                    cur = t.next.unwrap().1;
                }
            }
        }
        for (i, p) in self.pages.iter().enumerate() {
            for (j, s) in p.slots.iter().enumerate() {
                if let Slot::Normal(t) = s
                    && t.heap_only && !reached.contains(&(i, j)) {
                        return Err(format!("heap-only tuple {i}/{j} is unreachable"));
                    }
            }
        }
        Ok(())
    }
}

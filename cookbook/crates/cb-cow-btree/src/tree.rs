//! The copy-on-write tree, the write transaction, snapshot readers and the freelist.

use crate::disk::*;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

pub const NONE: u64 = u64::MAX;
const MAGIC: u64 = 0x434f57_42545245; // "COWBTRE"
const LEAF: u8 = 1;
const BRANCH: u8 = 2;
const FREELIST: u8 = 3;
/// Entries per leaf, per branch and per freelist page. The 8-byte header leaves room for 15 sixteen-byte entries.
pub const FANOUT: usize = 15;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Node {
    /// Sorted (key, value) pairs.
    Leaf(Vec<(u64, u64)>),
    /// (separator, child): the child covers keys from its separator up to the next separator. A separator is a lower bound,
    /// not always the exact smallest key, and the first child also takes everything below its separator.
    Branch(Vec<(u64, u64)>),
}

fn encode(n: &Node) -> [u8; PAGE] {
    let (kind, es) = match n {
        Node::Leaf(e) => (LEAF, e),
        Node::Branch(e) => (BRANCH, e),
    };
    assert!(es.len() <= FANOUT);
    let mut p = [0u8; PAGE];
    p[0] = kind;
    p[2..4].copy_from_slice(&(es.len() as u16).to_le_bytes());
    for (i, (a, b)) in es.iter().enumerate() {
        p[8 + i * 16..16 + i * 16].copy_from_slice(&a.to_le_bytes());
        p[16 + i * 16..24 + i * 16].copy_from_slice(&b.to_le_bytes());
    }
    seal(&mut p);
    p
}

/// Every tree and freelist page carries a checksum in header bytes 4..8 (the low 32 bits of the page's FNV hash taken with
/// those four bytes zero), so a flipped bit anywhere in the page is detected before the page is trusted.
fn seal(p: &mut [u8; PAGE]) {
    p[4..8].fill(0);
    let c = checksum(p) as u32;
    p[4..8].copy_from_slice(&c.to_le_bytes());
}

fn page_ok(p: &[u8; PAGE]) -> bool {
    let mut q = *p;
    let stored = u32::from_le_bytes([p[4], p[5], p[6], p[7]]);
    q[4..8].fill(0);
    checksum(&q) as u32 == stored
}

fn decode(p: &[u8; PAGE]) -> Node {
    let n = u16::from_le_bytes([p[2], p[3]]) as usize;
    let es: Vec<(u64, u64)> = (0..n)
        .map(|i| {
            (
                u64::from_le_bytes(p[8 + i * 16..16 + i * 16].try_into().unwrap()),
                u64::from_le_bytes(p[16 + i * 16..24 + i * 16].try_into().unwrap()),
            )
        })
        .collect();
    match p[0] {
        LEAF => Node::Leaf(es),
        BRANCH => Node::Branch(es),
        k => panic!("page of kind {k} where a tree node was expected"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Meta {
    txid: u64,
    root: u64,
    free_head: u64,
    npages: u64,
}

fn encode_meta(m: Meta) -> [u8; PAGE] {
    let mut p = [0u8; PAGE];
    for (i, v) in [MAGIC, m.txid, m.root, m.free_head, m.npages].iter().enumerate() {
        p[i * 8..i * 8 + 8].copy_from_slice(&v.to_le_bytes());
    }
    let c = checksum(&p[..40]);
    p[40..48].copy_from_slice(&c.to_le_bytes());
    p
}

/// A meta page counts only if its magic and checksum are right: a torn write fails here.
fn decode_meta(p: &[u8; PAGE]) -> Option<Meta> {
    let w = |i: usize| u64::from_le_bytes(p[i * 8..i * 8 + 8].try_into().unwrap());
    if w(0) != MAGIC || w(5) != checksum(&p[..40]) {
        return None;
    }
    Some(Meta { txid: w(1), root: w(2), free_head: w(3), npages: w(4) })
}

type Readers = Rc<RefCell<BTreeMap<u64, usize>>>;

/// A consistent view of the tree as of one commit. Holding it keeps the pages that version needs from being reused.
pub struct Snapshot {
    pub txid: u64,
    root: u64,
    readers: Readers,
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        let mut r = self.readers.borrow_mut();
        let n = r.get_mut(&self.txid).unwrap();
        *n -= 1;
        if *n == 0 {
            r.remove(&self.txid);
        }
    }
}

impl Snapshot {
    pub fn get(&self, db: &Db, key: u64) -> Option<u64> {
        get_from(&db.disk, self.root, key)
    }
    pub fn range(&self, db: &Db, lo: u64, hi: u64) -> Vec<(u64, u64)> {
        let mut out = Vec::new();
        range_from(&db.disk, self.root, lo, hi, &mut out);
        out
    }
}

fn read(disk: &Disk, page: u64) -> Node {
    let p = disk.read(page as usize);
    // `Db::open` already checked every reachable page; this guards against damage after open.
    assert!(page_ok(&p), "page {page} fails its checksum");
    decode(&p)
}

/// Walk the whole tree from `root` and check every page: in range, checksum, kind, entry count and order. Returns the
/// first problem. Depth is bounded so a cycle made by damage cannot loop forever.
fn verify_tree(disk: &Disk, page: u64, npages: u64, depth: usize) -> Result<(), String> {
    if page == NONE {
        return Ok(());
    }
    if depth > 64 {
        return Err("tree is too deep: a cycle".into());
    }
    if page < 2 || page >= npages || page as usize >= disk.len() {
        return Err(format!("page number {page} is outside the file"));
    }
    let p = disk.read(page as usize);
    if !page_ok(&p) {
        return Err(format!("page {page} fails its checksum"));
    }
    let n = u16::from_le_bytes([p[2], p[3]]) as usize;
    if n > FANOUT || (p[0] != LEAF && p[0] != BRANCH) {
        return Err(format!("page {page} has kind {} and {n} entries", p[0]));
    }
    match decode(&p) {
        Node::Leaf(es) | Node::Branch(es) if es.windows(2).any(|w| w[0].0 >= w[1].0) => Err(format!("page {page} keys are not sorted")),
        Node::Leaf(_) => Ok(()),
        Node::Branch(es) => es.iter().try_for_each(|e| verify_tree(disk, e.1, npages, depth + 1)),
    }
}

fn pick(entries: &[(u64, u64)], key: u64) -> usize {
    entries.partition_point(|e| e.0 <= key).saturating_sub(1)
}

fn get_from(disk: &Disk, root: u64, key: u64) -> Option<u64> {
    let mut page = root;
    while page != NONE {
        match read(disk, page) {
            Node::Leaf(es) => return es.binary_search_by_key(&key, |e| e.0).ok().map(|i| es[i].1),
            Node::Branch(es) => page = es[pick(&es, key)].1,
        }
    }
    None
}

fn range_from(disk: &Disk, page: u64, lo: u64, hi: u64, out: &mut Vec<(u64, u64)>) {
    if page == NONE {
        return;
    }
    match read(disk, page) {
        Node::Leaf(es) => out.extend(es.into_iter().filter(|e| lo <= e.0 && e.0 < hi)),
        Node::Branch(es) => {
            // No sibling pointers exist, so the scan is a depth-first walk that skips children outside [lo, hi).
            for (i, (_, c)) in es.iter().enumerate() {
                let next_sep = es.get(i + 1).map_or(u64::MAX, |e| e.0);
                if next_sep > lo && (i == 0 || es[i].0 < hi) {
                    range_from(disk, *c, lo, hi, out);
                }
            }
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct Stats {
    pub height: usize,
    pub tree_pages: usize,
    pub free_pages: usize,
    pub chain_pages: usize,
    pub file_pages: usize,
    pub commits: u64,
    pub pages_written: u64,
}

pub struct Db {
    pub disk: Disk,
    pub txid: u64,
    root: u64,
    free_head: u64,
    npages: u64,
    /// Pages no committed version at or after `txid freed` can reach: (txid that freed it, page).
    free: Vec<(u64, u64)>,
    /// The pages that hold the persisted freelist.
    chain: Vec<u64>,
    readers: Readers,
    pub commits: u64,
}

impl Db {
    pub fn create() -> Db {
        let mut disk = Disk::new();
        disk.write(0, encode_meta(Meta { txid: 0, root: NONE, free_head: NONE, npages: 2 }));
        disk.write(1, [0; PAGE]); // blank: not a valid meta page yet
        disk.sync();
        Db { disk, txid: 0, root: NONE, free_head: NONE, npages: 2, free: vec![], chain: vec![], readers: Default::default(), commits: 0 }
    }

    /// Open a file after a crash or a clean stop: read both meta pages, take the newer valid one. That is all of recovery.
    pub fn open(disk: Disk) -> Result<Db, String> {
        if disk.len() < 2 {
            return Err("file too short".into());
        }
        let m0 = decode_meta(&disk.read(0));
        let m1 = decode_meta(&disk.read(1));
        let m = match (m0, m1) {
            (Some(a), Some(b)) => if a.txid >= b.txid { a } else { b },
            (Some(a), None) | (None, Some(a)) => a,
            (None, None) => return Err("no valid meta page".into()),
        };
        let (mut free, mut chain) = (Vec::new(), Vec::new());
        let mut p = m.free_head;
        while p != NONE {
            if p < 2 || p >= m.npages || p as usize >= disk.len() || chain.len() > disk.len() {
                return Err(format!("freelist page number {p} is outside the file"));
            }
            let page = disk.read(p as usize);
            if page[0] != FREELIST || !page_ok(&page) {
                return Err(format!("page {p} is not a valid freelist page"));
            }
            chain.push(p);
            let n = u16::from_le_bytes([page[2], page[3]]) as usize;
            if n > FANOUT {
                return Err(format!("freelist page {p} claims {n} entries"));
            }
            for i in 0..n {
                let a = u64::from_le_bytes(page[16 + i * 16..24 + i * 16].try_into().unwrap());
                let b = u64::from_le_bytes(page[24 + i * 16..32 + i * 16].try_into().unwrap());
                free.push((a, b));
            }
            p = u64::from_le_bytes(page[8..16].try_into().unwrap());
        }
        verify_tree(&disk, m.root, m.npages, 0)?;
        Ok(Db { disk, txid: m.txid, root: m.root, free_head: m.free_head, npages: m.npages, free, chain, readers: Default::default(), commits: 0 })
    }

    pub fn get(&self, key: u64) -> Option<u64> {
        get_from(&self.disk, self.root, key)
    }
    pub fn range(&self, lo: u64, hi: u64) -> Vec<(u64, u64)> {
        let mut out = Vec::new();
        range_from(&self.disk, self.root, lo, hi, &mut out);
        out
    }
    pub fn begin_read(&self) -> Snapshot {
        *self.readers.borrow_mut().entry(self.txid).or_insert(0) += 1;
        Snapshot { txid: self.txid, root: self.root, readers: self.readers.clone() }
    }
    fn oldest_reader(&self) -> u64 {
        self.readers.borrow().keys().next().copied().unwrap_or(u64::MAX)
    }

    /// Run one write transaction. Dropping the closure's work without `Ok` leaves the database as it was.
    pub fn write<R>(&mut self, f: impl FnOnce(&mut Txn) -> R) -> R {
        let mut t = Txn {
            txid: self.txid + 1,
            root: self.root,
            npages: self.npages,
            free: self.free.clone(),
            oldest_reader: self.oldest_reader(),
            last_committed: self.txid,
            created: BTreeSet::new(),
            local_free: Vec::new(),
            freed_old: Vec::new(),
            disk: &mut self.disk,
        };
        let r = f(&mut t);
        let (txid, root, npages, mut free, freed_old) = (t.txid, t.root, t.npages, t.free, t.freed_old);
        let mut npages = npages;
        // Replaced tree pages wait for the readers that may still need them. Two kinds of garbage no reader can ever reach are
        // tagged 0, "reusable by the next transaction": pages made and discarded inside this transaction, and the old freelist
        // pages (readers hold tree roots, never the freelist).
        let mut garbage: Vec<(u64, u64)> = freed_old.into_iter().map(|p| (txid, p)).collect();
        garbage.extend(t.local_free.into_iter().map(|p| (0, p)));
        garbage.extend(self.chain.iter().map(|p| (0, *p)));
        // The new freelist is written into pages taken from the freelist's own garbage of earlier commits (tag 0), and only
        // appended to the file when there are none. Taking a page shortens the list, so recompute how many pages it needs.
        let mut picked: Vec<u64> = Vec::new();
        while picked.len() < (free.len() + garbage.len()).div_ceil(FANOUT) {
            if let Some(i) = free.iter().position(|(t, _)| *t == 0) {
                picked.push(free.remove(i).1);
            } else {
                picked.push(npages);
                npages += 1;
            }
        }
        free.extend(garbage);
        let mut chain = Vec::new();
        let mut next = NONE;
        for (part, no) in free.chunks(FANOUT).rev().zip(picked.iter().rev()) {
            let no = *no;
            let mut p = [0u8; PAGE];
            p[0] = FREELIST;
            p[2..4].copy_from_slice(&(part.len() as u16).to_le_bytes());
            p[8..16].copy_from_slice(&next.to_le_bytes());
            for (i, (a, b)) in part.iter().enumerate() {
                p[16 + i * 16..24 + i * 16].copy_from_slice(&a.to_le_bytes());
                p[24 + i * 16..32 + i * 16].copy_from_slice(&b.to_le_bytes());
            }
            seal(&mut p);
            self.disk.write(no as usize, p);
            chain.push(no);
            next = no;
        }
        // First barrier: every page the new version needs is on disk before anything points at it.
        self.disk.sync();
        // The commit itself: one small write to the meta page that the OLD version does not use, then a second barrier.
        let meta = Meta { txid, root, free_head: next, npages };
        self.disk.write((txid % 2) as usize, encode_meta(meta));
        self.disk.sync();
        self.txid = txid;
        self.root = root;
        self.free_head = next;
        self.npages = npages;
        self.free = free;
        self.chain = chain;
        self.commits += 1;
        r
    }

    pub fn stats(&self) -> Stats {
        let mut height = 0;
        let mut p = self.root;
        while p != NONE {
            height += 1;
            match read(&self.disk, p) {
                Node::Leaf(_) => break,
                Node::Branch(es) => p = es[0].1,
            }
        }
        Stats {
            height,
            tree_pages: self.reachable().len(),
            free_pages: self.free.len(),
            chain_pages: self.chain.len(),
            file_pages: self.npages as usize,
            commits: self.commits,
            pages_written: self.disk.writes,
        }
    }

    fn reachable(&self) -> Vec<u64> {
        fn walk(d: &Disk, p: u64, out: &mut Vec<u64>) {
            out.push(p);
            if let Node::Branch(es) = read(d, p) {
                for (_, c) in es {
                    walk(d, c, out);
                }
            }
        }
        let mut v = Vec::new();
        if self.root != NONE {
            walk(&self.disk, self.root, &mut v);
        }
        v
    }

    /// Every invariant: keys sorted and within separators, and every page of the file is in exactly one place (a meta page, the
    /// current tree, the freelist, or the freelist's own chain). A page in none of them is a leak; in two, a double use.
    pub fn check(&self) -> Result<(), String> {
        fn walk(d: &Disk, p: u64, lo: u64, hi: u64, last: &mut Option<u64>) -> Result<(), String> {
            match read(d, p) {
                Node::Leaf(es) => {
                    for (k, _) in es {
                        if k < lo || k >= hi || last.is_some_and(|l| l >= k) {
                            return Err(format!("leaf {p}: key {k} out of order or outside [{lo}, {hi})"));
                        }
                        *last = Some(k);
                    }
                }
                Node::Branch(es) => {
                    if es.is_empty() {
                        return Err(format!("branch {p} is empty"));
                    }
                    for (i, (s, c)) in es.iter().enumerate() {
                        let next = es.get(i + 1).map_or(hi, |e| e.0);
                        walk(d, *c, if i == 0 { lo } else { *s }, next, last)?;
                    }
                }
            }
            Ok(())
        }
        if self.root != NONE {
            walk(&self.disk, self.root, 0, u64::MAX, &mut None)?;
        }
        let mut seen: BTreeMap<u64, &str> = BTreeMap::new();
        let mut claim = |p: u64, who: &'static str| -> Result<(), String> {
            if let Some(o) = seen.insert(p, who) {
                return Err(format!("page {p} is both {o} and {who}"));
            }
            Ok(())
        };
        claim(0, "meta")?;
        claim(1, "meta")?;
        for p in self.reachable() {
            claim(p, "in the tree")?;
        }
        for (_, p) in &self.free {
            claim(*p, "free")?;
        }
        for p in &self.chain {
            claim(*p, "a freelist page")?;
        }
        for p in 0..self.npages {
            if !seen.contains_key(&p) {
                return Err(format!("page {p} leaked: in no tree, no freelist and no chain"));
            }
        }
        Ok(())
    }
}

/// The one write transaction. It copies pages and never changes one that a committed version reaches.
pub struct Txn<'a> {
    pub txid: u64,
    root: u64,
    npages: u64,
    free: Vec<(u64, u64)>,
    oldest_reader: u64,
    last_committed: u64,
    /// Pages this transaction made. Nobody else can see them, so they may be rewritten or recycled at once.
    created: BTreeSet<u64>,
    local_free: Vec<u64>,
    freed_old: Vec<u64>,
    disk: &'a mut Disk,
}

impl Txn<'_> {
    fn alloc(&mut self) -> u64 {
        let p = if let Some(p) = self.local_free.pop() {
            p
        } else if let Some(i) = self.free.iter().position(|(t, _)| *t <= self.last_committed && *t <= self.oldest_reader) {
            // Reusable: the version that freed it is committed, and no reader holds an older version that still needs it.
            self.free.remove(i).1
        } else {
            self.npages += 1;
            self.npages - 1
        };
        self.created.insert(p);
        p
    }
    fn release(&mut self, p: u64) {
        if self.created.remove(&p) {
            self.local_free.push(p);
        } else {
            self.freed_old.push(p);
        }
    }
    fn put_node(&mut self, n: &Node) -> u64 {
        let p = self.alloc();
        self.disk.write(p as usize, encode(n));
        p
    }

    pub fn get(&self, key: u64) -> Option<u64> {
        get_from(self.disk, self.root, key)
    }

    pub fn put(&mut self, key: u64, val: u64) {
        if self.root == NONE {
            self.root = self.put_node(&Node::Leaf(vec![(key, val)]));
            return;
        }
        let parts = self.insert(self.root, key, val);
        self.root = if parts.len() == 1 { parts[0].1 } else { self.put_node(&Node::Branch(parts)) };
    }

    /// Insert under `page`; returns the one or two (separator, page) entries that replace it in its parent. The parent keeps the
    /// replaced entry's separator for the left piece, which is still a valid lower bound.
    fn insert(&mut self, page: u64, key: u64, val: u64) -> Vec<(u64, u64)> {
        let (is_branch, mut es) = match read(self.disk, page) {
            Node::Leaf(mut es) => {
                match es.binary_search_by_key(&key, |e| e.0) {
                    Ok(i) => es[i].1 = val,
                    Err(i) => es.insert(i, (key, val)),
                }
                (false, es)
            }
            Node::Branch(mut es) => {
                let i = pick(&es, key);
                let mut parts = self.insert(es[i].1, key, val);
                parts[0].0 = es[i].0;
                es.splice(i..=i, parts);
                (true, es)
            }
        };
        self.release(page);
        let wrap = |v: Vec<(u64, u64)>| if is_branch { Node::Branch(v) } else { Node::Leaf(v) };
        if es.len() <= FANOUT {
            let sep = es[0].0;
            return vec![(sep, self.put_node(&wrap(es)))];
        }
        let right = es.split_off(es.len() / 2);
        let (ls, rs) = (es[0].0, right[0].0);
        let l = self.put_node(&wrap(es));
        let r = self.put_node(&wrap(right));
        vec![(ls, l), (rs, r)]
    }

    /// Remove a key. Returns whether it was there. An absent key copies nothing.
    pub fn delete(&mut self, key: u64) -> bool {
        if self.get(key).is_none() {
            return false;
        }
        match self.remove(self.root, key) {
            Some(p) => self.root = p,
            None => self.root = NONE,
        }
        // A root branch with one child is a wasted level: make the child the root.
        while self.root != NONE {
            match read(self.disk, self.root) {
                Node::Branch(es) if es.len() == 1 => {
                    let old = self.root;
                    self.root = es[0].1;
                    self.release(old);
                }
                _ => break,
            }
        }
        true
    }

    /// Returns the replacement page, or None if the node became empty.
    fn remove(&mut self, page: u64, key: u64) -> Option<u64> {
        let n = match read(self.disk, page) {
            Node::Leaf(mut es) => {
                es.retain(|e| e.0 != key);
                Node::Leaf(es)
            }
            Node::Branch(mut es) => {
                let i = pick(&es, key);
                match self.remove(es[i].1, key) {
                    Some(p) => es[i].1 = p,
                    None => {
                        es.remove(i);
                    }
                }
                Node::Branch(es)
            }
        };
        self.release(page);
        let empty = match &n {
            Node::Leaf(e) | Node::Branch(e) => e.is_empty(),
        };
        if empty { None } else { Some(self.put_node(&n)) }
    }
}

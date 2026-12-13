//! The B+tree: descent with latch crabbing, split and merge, redo recovery and the range iterator.
//!
//! LATCH CRABBING. A writer takes exclusive latches top to bottom. Having latched a child it asks "is this child SAFE?" (an
//! insert cannot split it, a delete cannot underflow it). If so, nothing above it can change in this operation, so every
//! ancestor latch is released at once; otherwise the ancestors stay latched because a split or merge may need them. The
//! meta page (id 0, holding the root id) is the parent of the root, so "the root changes" needs no special lock: it is just
//! the top of the path. Readers crab hand over hand with shared latches: latch the child, then release the parent.
//! Latches are always taken top-down and, for merges, parent before sibling, so no cycle of waiters can form. Iterators
//! never hold a latch between calls (they reseek from the root after each leaf), so they cannot deadlock with a merge.

use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex, RwLock};

use crate::page::{self, FIT, Node};
use crate::pool::{BufferPool, PoolStats, WriteGuard};
use crate::storage::{PAGE_SIZE, PageBuf, Storage};
use crate::wal::Wal;

/// How full a node may get. Small values make deep trees from few keys, which is how the tests reach merges and root changes.
#[derive(Clone, Copy, Debug)]
pub struct Params {
    pub leaf_max: usize,
    pub internal_max: usize,
}

impl Default for Params {
    fn default() -> Self {
        Params { leaf_max: FIT, internal_max: FIT }
    }
}

impl Params {
    pub fn new(leaf_max: usize, internal_max: usize) -> Self {
        assert!((3..=FIT).contains(&leaf_max) && (3..=FIT).contains(&internal_max));
        Params { leaf_max, internal_max }
    }
    fn min_leaf(&self) -> usize {
        self.leaf_max.div_ceil(2)
    }
    fn min_internal(&self) -> usize {
        self.internal_max / 2
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Op {
    Insert,
    Remove,
}

#[derive(Debug, PartialEq)]
pub struct Shape {
    pub height: usize,
    pub leaves: usize,
    pub internals: usize,
    pub entries: usize,
    pub pages: u64,
    pub free_pages: usize,
}

pub struct BTree {
    pool: BufferPool,
    storage: Arc<dyn Storage>,
    wal: Wal,
    free: Mutex<Vec<u64>>,
    params: Params,
    /// Operations hold it shared; `checkpoint` holds it exclusive so it sees no half-finished operation.
    gate: RwLock<()>,
}

type Path<'a> = Vec<WriteGuard<'a>>;

impl BTree {
    /// Open the tree on `storage`: format it if empty, otherwise recover from the log first. Panics on a damaged file; use
    /// `try_open` for storage you do not trust.
    pub fn open(storage: Arc<dyn Storage>, frames: usize, params: Params) -> BTree {
        Self::try_open(storage, frames, params).unwrap_or_else(|e| panic!("cannot open the tree: {e}"))
    }

    /// Like `open`, but a damaged file is an `Err`. After recovery every page is checked (checksum), and the tree is walked
    /// from the meta page: page numbers in range, kinds, entry counts, key order, no page reached twice, bounded depth.
    pub fn try_open(storage: Arc<dyn Storage>, frames: usize, params: Params) -> Result<BTree, String> {
        if storage.num_pages() == 0 {
            let id = storage.allocate();
            assert_eq!(id, 0);
            let mut meta = [0u8; PAGE_SIZE];
            meta[0] = page::META;
            page::seal(&mut meta);
            storage.write_page(0, &meta);
            storage.sync_pages();
        } else {
            Self::recover(&*storage)?;
        }
        let (mut max_lsn, mut free) = (0, Vec::new());
        let mut buf = [0u8; PAGE_SIZE];
        // a crash between allocating page 0 and writing it leaves a blank meta page: format it
        storage.read_page(0, &mut buf);
        if buf.iter().all(|&b| b == 0) {
            buf[0] = page::META;
            page::seal(&mut buf);
            storage.write_page(0, &buf);
            storage.sync_pages();
        }
        for id in 0..storage.num_pages() {
            storage.read_page(id, &mut buf);
            if !page::page_ok(&buf) {
                return Err(format!("page {id} fails its checksum"));
            }
            max_lsn = max_lsn.max(page::lsn(&buf));
            if id > 0 && page::kind(&buf) == page::FREE {
                free.push(id);
            }
        }
        Self::verify(&*storage)?;
        free.reverse();
        let wal = Wal::new(storage.clone(), max_lsn + 1);
        let pool = BufferPool::new(storage.clone(), frames, wal.durable.clone());
        Ok(BTree { pool, storage, wal, free: Mutex::new(free), params, gate: RwLock::new(()) })
    }

    fn verify(storage: &dyn Storage) -> Result<(), String> {
        let mut buf = [0u8; PAGE_SIZE];
        storage.read_page(0, &mut buf);
        if page::kind(&buf) != page::META {
            return Err("page 0 is not the meta page".into());
        }
        let n = storage.num_pages();
        let mut seen = HashSet::new();
        let mut stack = vec![(page::aux(&buf), 0usize)];
        while let Some((id, depth)) = stack.pop() {
            if id == 0 {
                continue; // an empty tree
            }
            if id >= n || depth > 64 || !seen.insert(id) {
                return Err(format!("page {id} is out of range, reached twice or too deep"));
            }
            storage.read_page(id, &mut buf);
            let (k, cnt) = (page::kind(&buf), page::n(&buf));
            if (k != page::LEAF && k != page::INTERNAL) || cnt > FIT {
                return Err(format!("page {id} has kind {k} and {cnt} entries"));
            }
            if (1..cnt).any(|i| page::key_at(&buf, i - 1) >= page::key_at(&buf, i)) {
                return Err(format!("page {id}: keys are not sorted"));
            }
            if k == page::INTERNAL {
                stack.push((page::aux(&buf), depth + 1));
                stack.extend((0..cnt).map(|i| (page::word_at(&buf, i), depth + 1)));
            } else if page::aux(&buf) >= n {
                return Err(format!("leaf {id} points to a next leaf outside the file"));
            }
        }
        Ok(())
    }

    /// Redo: apply each intact record's page images in log order (skipping a page that already holds a NEWER record's image),
    /// then make that durable and empty the log. Replaying twice (a crash during recovery) is harmless: images are whole pages.
    fn recover(storage: &dyn Storage) -> Result<(), String> {
        let mut buf = [0u8; PAGE_SIZE];
        for rec in Wal::read_records(storage) {
            for (id, img) in rec.images {
                if id > storage.num_pages() + (1 << 20) {
                    return Err(format!("the log names page {id}, far beyond the file"));
                }
                while id >= storage.num_pages() {
                    storage.allocate();
                }
                storage.read_page(id, &mut buf);
                // `<=`, not `<`: the image is a whole page, so redoing it is always safe, and a page written to disk in pieces
                // can carry the NEW lsn in its first sector while the rest is old. A page that fails its checksum (a torn
                // write) is always replaced.
                if !page::page_ok(&buf) || page::lsn(&buf) <= rec.lsn {
                    let mut img = img;
                    page::seal(&mut img);
                    storage.write_page(id, &img);
                }
            }
        }
        storage.sync_pages();
        storage.log_truncate();
        Ok(())
    }

    pub fn params(&self) -> Params {
        self.params
    }
    pub fn pool_stats(&self) -> PoolStats {
        self.pool.stats()
    }

    /// Write every dirty page, sync, and empty the log: recovery then starts from this point.
    pub fn checkpoint(&self) {
        let _g = self.gate.write().unwrap();
        self.pool.flush_all();
        self.storage.log_truncate();
    }

    fn alloc_page(&self) -> u64 {
        match self.free.lock().unwrap().pop() {
            Some(id) => id,
            None => self.storage.allocate(),
        }
    }

    fn commit<'a>(&self, path: &mut Path<'a>, extras: &mut Path<'a>, freed: Vec<u64>) {
        let mut items: Vec<(u64, &mut PageBuf)> =
            path.iter_mut().chain(extras.iter_mut()).filter(|g| g.touched).map(|g| (g.id, &mut **g)).collect();
        self.wal.commit(&mut items);
        self.free.lock().unwrap().extend(freed);
    }

    // ---- reads ----------------------------------------------------------------------------------------------------

    pub fn get(&self, key: u64) -> Option<u64> {
        let _gate = self.gate.read().unwrap();
        let meta = self.pool.read(0);
        let root = page::aux(&meta);
        if root == 0 {
            return None;
        }
        let mut g = self.pool.read(root);
        drop(meta);
        loop {
            if page::kind(&g) == page::LEAF {
                let i = page::lower_bound(&g, key);
                return (i < page::n(&g) && page::key_at(&g, i) == key).then(|| page::word_at(&g, i));
            }
            let child = page::child_for(&g, key);
            g = self.pool.read(child); // child latched before the parent guard is dropped
        }
    }

    /// Entries with key >= `lo` from the first leaf that has any (a batch of at most one leaf, usually).
    fn scan_from(&self, lo: u64) -> Vec<(u64, u64)> {
        let _gate = self.gate.read().unwrap();
        'retry: loop {
            let meta = self.pool.read(0);
            let root = page::aux(&meta);
            if root == 0 {
                return Vec::new();
            }
            let mut g = self.pool.read(root);
            drop(meta);
            while page::kind(&g) != page::LEAF {
                let child = page::child_for(&g, lo);
                g = self.pool.read(child);
            }
            loop {
                let start = page::lower_bound(&g, lo);
                let out: Vec<(u64, u64)> = (start..page::n(&g)).map(|i| (page::key_at(&g, i), page::word_at(&g, i))).collect();
                let next = page::aux(&g);
                if !out.is_empty() || next == 0 {
                    return out;
                }
                // Moving right while holding this leaf is safe: it cannot split or merge under our shared latch. We only try:
                // a merge latches left-to-right siblings from the other side, so waiting here could deadlock.
                match self.pool.try_read(next) {
                    Some(ng) => g = ng,
                    None => {
                        drop(g);
                        std::thread::yield_now();
                        continue 'retry;
                    }
                }
            }
        }
    }

    /// Entries with `lo <= key < hi` (`hi = None` for no upper bound), in key order. The iterator is weakly consistent: it
    /// sees each key that was present for its whole lifetime exactly once, and may or may not see concurrent changes.
    pub fn range(&self, lo: u64, hi: Option<u64>) -> Range<'_> {
        Range { tree: self, next: Some(lo), hi, buf: VecDeque::new() }
    }

    pub fn to_vec(&self) -> Vec<(u64, u64)> {
        self.range(0, None).collect()
    }

    // ---- writes ---------------------------------------------------------------------------------------------------

    /// Latch top-down, releasing ancestors whenever a node is safe for `op`. The first latch in the returned path is the
    /// meta page when the root itself might change, and the root id is returned so callers know which node is the root.
    fn descend_write(&self, key: u64, op: Op) -> (Path<'_>, u64) {
        let meta = self.pool.write(0);
        let root = page::aux(&meta);
        let mut path = vec![meta];
        if root == 0 {
            return (path, 0);
        }
        let mut cur = root;
        loop {
            let g = self.pool.write(cur);
            let leaf = page::kind(&g) == page::LEAF;
            let n = page::n(&g);
            let safe = match op {
                Op::Insert => n < if leaf { self.params.leaf_max } else { self.params.internal_max },
                Op::Remove if cur == root => n > 1,
                Op::Remove => n > if leaf { self.params.min_leaf() } else { self.params.min_internal() },
            };
            if safe {
                path.clear(); // every ancestor latch goes
            }
            let next = if leaf { 0 } else { page::child_for(&g, key) };
            path.push(g);
            if leaf {
                return (path, root);
            }
            cur = next;
        }
    }

    pub fn insert(&self, key: u64, val: u64) -> Option<u64> {
        let _gate = self.gate.read().unwrap();
        let (mut path, _root) = self.descend_write(key, Op::Insert);
        let mut extras: Path = Vec::new();
        if path[0].id == 0 && path.len() == 1 {
            // Empty tree: the first leaf is the root.
            let id = self.alloc_page();
            let mut g = self.pool.write(id);
            page::encode(&Node { leaf: true, keys: vec![key], vals: vec![val], next: 0 }, &mut g);
            page::set_aux(&mut path[0], id);
            extras.push(g);
            self.commit(&mut path, &mut extras, vec![]);
            return None;
        }
        let mut level = path.len() - 1;
        let mut node = page::decode(&path[level]);
        let pos = node.keys.partition_point(|&k| k < key);
        if pos < node.keys.len() && node.keys[pos] == key {
            let old = std::mem::replace(&mut node.vals[pos], val);
            page::encode(&node, &mut path[level]);
            self.commit(&mut path, &mut extras, vec![]);
            return Some(old);
        }
        node.keys.insert(pos, key);
        node.vals.insert(pos, val);
        loop {
            let max = if node.leaf { self.params.leaf_max } else { self.params.internal_max };
            if node.keys.len() <= max {
                page::encode(&node, &mut path[level]);
                break;
            }
            // Split: the left half stays in this page, the right half moves to a new page, the separator goes up.
            let new_id = self.alloc_page();
            let mut ng = self.pool.write(new_id);
            let left_id = path[level].id;
            let (sep, right) = if node.leaf {
                let mid = node.keys.len() / 2;
                let right = Node { leaf: true, keys: node.keys.split_off(mid), vals: node.vals.split_off(mid), next: node.next };
                node.next = new_id;
                (right.keys[0], right)
            } else {
                let mid = node.keys.len() / 2;
                let mut rk = node.keys.split_off(mid);
                let sep = rk.remove(0);
                let rv = node.vals.split_off(mid + 1);
                (sep, Node { leaf: false, keys: rk, vals: rv, next: 0 })
            };
            page::encode(&node, &mut path[level]);
            page::encode(&right, &mut ng);
            extras.push(ng);
            assert!(level > 0, "crabbing kept no parent for a node that had to split");
            level -= 1;
            if path[level].id == 0 {
                // The root split: a new root with two children, and the meta page points at it.
                let rid = self.alloc_page();
                let mut rg = self.pool.write(rid);
                page::encode(&Node { leaf: false, keys: vec![sep], vals: vec![left_id, new_id], next: 0 }, &mut rg);
                page::set_aux(&mut path[level], rid);
                extras.push(rg);
                break;
            }
            let mut parent = page::decode(&path[level]);
            let ci = parent.vals.iter().position(|&c| c == left_id).expect("parent lists the child we came from");
            parent.keys.insert(ci, sep);
            parent.vals.insert(ci + 1, new_id);
            node = parent;
        }
        self.commit(&mut path, &mut extras, vec![]);
        None
    }

    pub fn remove(&self, key: u64) -> Option<u64> {
        let _gate = self.gate.read().unwrap();
        let (mut path, root_id) = self.descend_write(key, Op::Remove);
        if root_id == 0 {
            return None;
        }
        let mut extras: Path = Vec::new();
        let mut freed: Vec<u64> = Vec::new();
        let mut level = path.len() - 1;
        let mut node = page::decode(&path[level]);
        let pos = node.keys.partition_point(|&k| k < key);
        if pos >= node.keys.len() || node.keys[pos] != key {
            return None; // nothing changed, nothing logged
        }
        node.keys.remove(pos);
        let old = node.vals.remove(pos);
        loop {
            let id = path[level].id;
            if id == root_id {
                if node.keys.is_empty() {
                    // An empty root leaf empties the tree; an internal root with one child hands the root to that child.
                    let new_root = if node.leaf { 0 } else { node.vals[0] };
                    assert!(level > 0 && path[level - 1].id == 0, "root change needs the meta page latched");
                    page::set_aux(&mut path[level - 1], new_root);
                    path[level].fill(0);
                    freed.push(id);
                } else {
                    page::encode(&node, &mut path[level]);
                }
                break;
            }
            let min = if node.leaf { self.params.min_leaf() } else { self.params.min_internal() };
            if node.keys.len() >= min {
                page::encode(&node, &mut path[level]);
                break;
            }
            // Underflow: merge with a sibling if both fit in one page, otherwise take entries from it.
            assert!(level > 0, "crabbing kept no parent for a node that had to merge");
            let pl = level - 1;
            let mut parent = page::decode(&path[pl]);
            let ci = parent.vals.iter().position(|&c| c == id).expect("parent lists the child we came from");
            let (sib_ci, sib_is_left) = if ci > 0 { (ci - 1, true) } else { (ci + 1, false) };
            let mut sg = self.pool.write(parent.vals[sib_ci]); // parent is latched, so this order cannot deadlock
            let sib = page::decode(&sg);
            let sep_idx = ci.min(sib_ci);
            let (mut left, mut right) = if sib_is_left { (sib, node) } else { (node, sib) };
            let (lg, rg): (&mut WriteGuard, &mut WriteGuard) =
                if sib_is_left { (&mut sg, &mut path[level]) } else { (&mut path[level], &mut sg) };
            let merged = if left.leaf {
                if left.keys.len() + right.keys.len() <= self.params.leaf_max {
                    left.keys.append(&mut right.keys);
                    left.vals.append(&mut right.vals);
                    left.next = right.next;
                    true
                } else {
                    let mut ks = std::mem::take(&mut left.keys);
                    let mut vs = std::mem::take(&mut left.vals);
                    ks.append(&mut right.keys);
                    vs.append(&mut right.vals);
                    let mid = ks.len() / 2;
                    right.keys = ks.split_off(mid);
                    right.vals = vs.split_off(mid);
                    left.keys = ks;
                    left.vals = vs;
                    parent.keys[sep_idx] = right.keys[0];
                    false
                }
            } else {
                let sep = parent.keys[sep_idx];
                if left.keys.len() + right.keys.len() < self.params.internal_max {
                    left.keys.push(sep);
                    left.keys.append(&mut right.keys);
                    left.vals.append(&mut right.vals);
                    true
                } else {
                    let mut ks = std::mem::take(&mut left.keys);
                    let mut vs = std::mem::take(&mut left.vals);
                    ks.push(sep);
                    ks.append(&mut right.keys);
                    vs.append(&mut right.vals);
                    let mid = ks.len() / 2;
                    right.keys = ks.split_off(mid + 1);
                    parent.keys[sep_idx] = ks.pop().unwrap();
                    right.vals = vs.split_off(mid + 1);
                    left.keys = ks;
                    left.vals = vs;
                    false
                }
            };
            page::encode(&left, lg);
            if merged {
                freed.push(rg.id);
                rg.fill(0);
                parent.keys.remove(sep_idx);
                parent.vals.remove(sep_idx + 1);
            } else {
                page::encode(&right, rg);
                page::encode(&parent, &mut path[pl]);
            }
            extras.push(sg);
            if !merged {
                break;
            }
            node = parent;
            level = pl;
        }
        self.commit(&mut path, &mut extras, freed);
        Some(old)
    }

    // ---- teaching aid ---------------------------------------------------------------------------------------------

    /// The tree as text, one line per page, level by level from the root. Meant for reading and for the README's examples.
    /// Quiescent only (it takes the gate exclusively).
    pub fn dump(&self) -> String {
        let _gate = self.gate.write().unwrap();
        let root = page::aux(&self.pool.read(0));
        if root == 0 {
            return "(empty)\n".into();
        }
        let mut out = String::new();
        let mut level = vec![root];
        while !level.is_empty() {
            let mut next = Vec::new();
            for id in level.drain(..) {
                let (node, _) = {
                    let g = self.pool.read(id);
                    (page::decode(&g), 0)
                };
                if node.leaf {
                    let items: Vec<String> = node.keys.iter().zip(&node.vals).map(|(k, v)| format!("{k}={v}")).collect();
                    out += &format!("  leaf  p{id}: [{}] -> p{}\n", items.join(" "), node.next);
                } else {
                    let ks: Vec<String> = node.keys.iter().map(|k| k.to_string()).collect();
                    let cs: Vec<String> = node.vals.iter().map(|c| format!("p{c}")).collect();
                    out += &format!("  inner p{id}: keys [{}] children [{}]\n", ks.join(" "), cs.join(" "));
                    next.extend(node.vals.iter().copied());
                }
            }
            out += "\n";
            level = next;
        }
        out
    }

    // ---- checking -------------------------------------------------------------------------------------------------

    /// Walk the whole tree and verify every structural invariant. Call when no operation is running.
    pub fn check(&self) -> Result<Shape, String> {
        let _gate = self.gate.write().unwrap();
        if self.pool.pinned() != 0 {
            return Err(format!("{} pages still pinned with no operation running", self.pool.pinned()));
        }
        let root = page::aux(&self.pool.read(0));
        let mut w = Walk::default();
        if root != 0 {
            self.walk(root, None, None, 1, true, &mut w)?;
        }
        for pair in w.leaves.windows(2) {
            if pair[0].1 != pair[1].0 {
                return Err(format!("leaf {} points to {}, but the next leaf in key order is {}", pair[0].0, pair[0].1, pair[1].0));
            }
        }
        if let Some(last) = w.leaves.last().filter(|l| l.1 != 0) {
            return Err(format!("last leaf {} has a next pointer {}", last.0, last.1));
        }
        if w.entries.windows(2).any(|p| p[0] >= p[1]) {
            return Err("entries are not strictly increasing in leaf order".into());
        }
        let free = self.free.lock().unwrap();
        let free_set: HashSet<u64> = free.iter().copied().collect();
        if free_set.len() != free.len() {
            return Err("a page is on the free list twice".into());
        }
        for id in 1..self.storage.num_pages() {
            match (w.reachable.contains(&id), free_set.contains(&id)) {
                (true, true) => return Err(format!("page {id} is in the tree and on the free list")),
                (false, false) => return Err(format!("page {id} leaked: neither reachable nor free")),
                (false, true) if page::kind(&self.pool.read(id)) != page::FREE => {
                    return Err(format!("free page {id} is not marked free"));
                }
                _ => {}
            }
        }
        Ok(Shape {
            height: w.height,
            leaves: w.leaves.len(),
            internals: w.internals,
            entries: w.entries.len(),
            pages: self.storage.num_pages(),
            free_pages: free.len(),
        })
    }

    fn walk(&self, id: u64, lo: Option<u64>, hi: Option<u64>, depth: usize, is_root: bool, w: &mut Walk) -> Result<(), String> {
        let node = {
            let g = self.pool.read(id);
            if !matches!(page::kind(&g), page::LEAF | page::INTERNAL) {
                return Err(format!("page {id} reached from the root has kind {}", page::kind(&g)));
            }
            (page::decode(&g), page::aux(&g))
        };
        let (node, aux) = node;
        if !w.reachable.insert(id) {
            return Err(format!("page {id} is reachable twice"));
        }
        if node.keys.windows(2).any(|p| p[0] >= p[1]) {
            return Err(format!("page {id}: keys not strictly increasing"));
        }
        if node.keys.first().is_some_and(|&k| lo.is_some_and(|l| k < l)) || node.keys.last().is_some_and(|&k| hi.is_some_and(|h| k >= h)) {
            return Err(format!("page {id}: a key lies outside the range its parent promised ({lo:?}..{hi:?})"));
        }
        let (max, min) = if node.leaf {
            (self.params.leaf_max, self.params.min_leaf())
        } else {
            (self.params.internal_max, self.params.min_internal())
        };
        if node.keys.len() > max {
            return Err(format!("page {id}: {} keys over the maximum {max}", node.keys.len()));
        }
        if is_root {
            if node.keys.is_empty() {
                return Err(format!("root page {id} is empty"));
            }
        } else if node.keys.len() < min {
            return Err(format!("page {id}: {} keys under the minimum {min}", node.keys.len()));
        }
        if node.leaf {
            match w.leaf_depth {
                None => w.leaf_depth = Some(depth),
                Some(d) if d != depth => return Err(format!("leaf {id} at depth {depth}, others at {d}")),
                _ => {}
            }
            w.height = depth;
            w.leaves.push((id, aux));
            w.entries.extend(node.keys.iter().copied().zip(node.vals.iter().copied()));
            return Ok(());
        }
        w.internals += 1;
        if node.vals.len() != node.keys.len() + 1 {
            return Err(format!("page {id}: {} keys but {} children", node.keys.len(), node.vals.len()));
        }
        for (i, &child) in node.vals.iter().enumerate() {
            let clo = if i == 0 { lo } else { Some(node.keys[i - 1]) };
            let chi = if i == node.keys.len() { hi } else { Some(node.keys[i]) };
            self.walk(child, clo, chi, depth + 1, false, w)?;
        }
        Ok(())
    }
}

#[derive(Default)]
struct Walk {
    leaf_depth: Option<usize>,
    height: usize,
    internals: usize,
    leaves: Vec<(u64, u64)>, // (page id, next pointer) in key order
    entries: Vec<(u64, u64)>,
    reachable: HashSet<u64>,
}

pub struct Range<'a> {
    tree: &'a BTree,
    next: Option<u64>,
    hi: Option<u64>,
    buf: VecDeque<(u64, u64)>,
}

impl Iterator for Range<'_> {
    type Item = (u64, u64);
    fn next(&mut self) -> Option<(u64, u64)> {
        loop {
            if let Some(e) = self.buf.pop_front() {
                if self.hi.is_some_and(|h| e.0 >= h) {
                    self.next = None;
                    self.buf.clear();
                    return None;
                }
                return Some(e);
            }
            let lo = self.next?;
            let batch = self.tree.scan_from(lo);
            let Some(&(last, _)) = batch.last() else {
                self.next = None;
                return None;
            };
            self.next = last.checked_add(1);
            self.buf = batch.into();
        }
    }
}

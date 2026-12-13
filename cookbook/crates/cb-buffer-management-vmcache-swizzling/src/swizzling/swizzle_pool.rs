//! LeanStore-style pointer swizzling with a COOLING stage.
//!
//! A hot traversal follows swizzled swips and touches no hash table. To make room, the pool picks a RANDOM hot page
//! with no swizzled children, unswizzles its parent's swip and appends it to a FIFO. A page touched again while it is
//! cooling is rescued from a small table, with no I/O; one that reaches the end of the FIFO is evicted.
//! [`SwizzlePool::check_invariants`] checks the one-parent rule and every back-reference.

use std::collections::{HashMap, VecDeque};

use crate::Rng;
use crate::swizzling::node::{Disk, Node, Swip, Target};
use crate::swizzling::tree::{Pool, PoolStats};

#[derive(Clone, Copy, PartialEq, Debug)]
enum FState {
    Free,
    Hot,
    Cooling,
}
struct Frame {
    pid: u64,
    node: Node,
    state: FState,
    parent: Option<(usize, usize)>, // (frame, slot): the ONE swip that references this page. Valid only while Hot.
    dirty: bool,
    stamp: u64, // identifies the live FIFO entry of a cooling frame
}
impl Frame {
    fn empty() -> Frame {
        Frame {
            pid: 0,
            node: Node::Leaf {
                keys: vec![],
                vals: vec![],
            },
            state: FState::Free,
            parent: None,
            dirty: false,
            stamp: 0,
        }
    }
    fn has_swizzled_child(&self) -> bool {
        matches!(&self.node, Node::Inner { children, .. } if children.iter().any(|c| c.is_swizzled()))
    }
}

/// A buffer pool over a [`Disk`] that swizzles swips, with a cooling FIFO of about `cool_fraction` of its frames.
pub struct SwizzlePool {
    disk: Disk,
    frames: Vec<Frame>,
    free: Vec<usize>,
    root_pid: u64,
    root: Option<usize>, // the root swip lives in the tree handle; the root is never cooled
    fifo: VecDeque<(usize, u64)>,
    cooling: HashMap<u64, usize>, // the ONLY hash table, consulted only for unswizzled swips
    cool_target: usize,
    rng: Rng,
    next_stamp: u64,
    st: PoolStats,
}
impl SwizzlePool {
    pub fn new(disk: Disk, root_pid: u64, capacity: usize, cool_fraction: f64) -> SwizzlePool {
        assert!(
            capacity >= 8,
            "need room for a root-to-leaf path plus the cooling stage"
        );
        SwizzlePool {
            disk,
            frames: (0..capacity).map(|_| Frame::empty()).collect(),
            free: (0..capacity).rev().collect(),
            root_pid,
            root: None,
            fifo: VecDeque::new(),
            cooling: HashMap::new(),
            cool_target: ((capacity as f64 * cool_fraction) as usize).max(2),
            rng: Rng::new(7),
            next_stamp: 0,
            st: PoolStats::default(),
        }
    }
    fn set_swip(&mut self, parent: usize, slot: usize, s: Swip) {
        match &mut self.frames[parent].node {
            Node::Inner { children, .. } => children[slot] = s,
            Node::Leaf { .. } => unreachable!("leaves have no swips"),
        }
    }
    /// Move one random hot page into the cooling FIFO. `keep` is the node the traversal is standing on: it is PINNED.
    fn cool_one(&mut self, keep: Option<usize>) -> bool {
        let n = self.frames.len();
        let start = self.rng.below(n as u64) as usize;
        for probe in 0..n {
            let mut f = (start + probe) % n;
            if self.frames[f].state != FState::Hot {
                continue;
            }
            // a page with swizzled children cannot leave: walk down to a descendant that has none
            while self.frames[f].has_swizzled_child() {
                let Node::Inner { children, .. } = &self.frames[f].node else {
                    unreachable!()
                };
                let swz: Vec<usize> = children
                    .iter()
                    .filter_map(|c| match c.get() {
                        Target::Frame(x) => Some(x),
                        Target::Page(_) => None,
                    })
                    .collect();
                f = swz[self.rng.below(swz.len() as u64) as usize];
            }
            if Some(f) == keep || Some(f) == self.root {
                continue;
            }
            let (pf, slot) = self.frames[f]
                .parent
                .expect("a hot non-root page has a parent");
            let pid = self.frames[f].pid;
            self.set_swip(pf, slot, Swip::page(pid)); // UNSWIZZLE
            self.next_stamp += 1;
            let fr = &mut self.frames[f];
            fr.state = FState::Cooling;
            fr.parent = None; // the parent may now be evicted before we are
            fr.stamp = self.next_stamp;
            self.fifo.push_back((f, self.next_stamp));
            self.cooling.insert(pid, f);
            return true;
        }
        false
    }
    /// A free frame, evicting the oldest cooling page if necessary.
    fn allocate(&mut self, keep: Option<usize>) -> usize {
        // keep a supply of cooling pages once memory is full, so a victim has had its "second chance" window
        if self.free.is_empty() {
            while self.cooling.len() < self.cool_target && self.cool_one(keep) {}
        }
        if let Some(f) = self.free.pop() {
            return f;
        }
        while let Some((f, stamp)) = self.fifo.pop_front() {
            if self.frames[f].state != FState::Cooling || self.frames[f].stamp != stamp {
                continue; // stale entry: the page was rescued (and maybe cooled again later)
            }
            let pid = self.frames[f].pid;
            if self.frames[f].dirty {
                self.disk.write(pid, &self.frames[f].node);
            }
            self.cooling.remove(&pid);
            self.frames[f] = Frame::empty();
            self.st.evictions += 1;
            return f;
        }
        panic!("every frame is pinned");
    }
    fn load(&mut self, pid: u64, keep: Option<usize>) -> usize {
        let f = self.allocate(keep);
        self.st.misses += 1;
        self.frames[f] = Frame {
            pid,
            node: self.disk.read(pid),
            state: FState::Hot,
            parent: None,
            dirty: false,
            stamp: 0,
        };
        f
    }
    pub(crate) fn check_invariants(&self) {
        let mut refs = vec![0u32; self.frames.len()];
        let mut pids = HashMap::new();
        for (i, f) in self.frames.iter().enumerate() {
            if f.state == FState::Free {
                continue;
            }
            assert!(
                pids.insert(f.pid, i).is_none(),
                "page {} cached twice",
                f.pid
            );
            if f.state == FState::Cooling {
                assert_eq!(
                    self.cooling.get(&f.pid),
                    Some(&i),
                    "cooling page missing from the cooling table"
                );
                assert!(
                    !f.has_swizzled_child(),
                    "a cooling page holds a swizzled swip"
                );
            }
            if let Node::Inner { children, .. } = &f.node {
                for (slot, c) in children.iter().enumerate() {
                    if let Target::Frame(x) = c.get() {
                        assert_eq!(f.state, FState::Hot);
                        assert_eq!(
                            self.frames[x].state,
                            FState::Hot,
                            "swizzled swip to a non-hot frame (dangling)"
                        );
                        assert_eq!(
                            self.frames[x].parent,
                            Some((i, slot)),
                            "back-reference does not match the swip"
                        );
                        refs[x] += 1;
                    }
                }
            }
        }
        for (i, f) in self.frames.iter().enumerate() {
            let want = (f.state == FState::Hot && Some(i) != self.root) as u32;
            assert_eq!(
                refs[i], want,
                "frame {i} ({:?}) must be referenced by exactly {want} swizzled swips",
                f.state
            );
        }
        assert_eq!(
            self.cooling.len(),
            self.frames
                .iter()
                .filter(|f| f.state == FState::Cooling)
                .count()
        );
    }
}
impl Pool for SwizzlePool {
    fn root(&mut self) -> usize {
        self.st.node_accesses += 1;
        if let Some(r) = self.root {
            return r;
        }
        let f = self.load(self.root_pid, None);
        self.root = Some(f);
        f
    }
    fn child(&mut self, parent: usize, slot: usize) -> usize {
        self.st.node_accesses += 1;
        let Node::Inner { children, .. } = &self.frames[parent].node else {
            unreachable!()
        };
        let pid = match children[slot].get() {
            Target::Frame(f) => return f, // HOT PATH: no lookup, no bookkeeping, nothing written
            Target::Page(p) => p,
        };
        self.st.hash_lookups += 1;
        let f = match self.cooling.remove(&pid) {
            Some(f) => {
                self.st.rescues += 1; // second chance: still resident, no I/O
                self.frames[f].state = FState::Hot;
                f
            }
            None => self.load(pid, Some(parent)),
        };
        self.frames[f].parent = Some((parent, slot));
        self.set_swip(parent, slot, Swip::frame(f)); // SWIZZLE
        self.st.swizzles += 1;
        f
    }
    fn node(&mut self, f: usize) -> &mut Node {
        &mut self.frames[f].node
    }
    fn mark_dirty(&mut self, f: usize) {
        self.frames[f].dirty = true;
    }
    fn flush(&mut self) {
        for i in 0..self.frames.len() {
            if self.frames[i].state != FState::Free && self.frames[i].dirty {
                let mut image = self.frames[i].node.clone();
                if let Node::Inner { children, .. } = &mut image {
                    for c in children {
                        if let Target::Frame(x) = c.get() {
                            *c = Swip::page(self.frames[x].pid); // unswizzle the COPY that goes to disk
                        }
                    }
                }
                self.disk.write(self.frames[i].pid, &image);
                self.frames[i].dirty = false;
            }
        }
    }
    fn stats(&self) -> PoolStats {
        self.st
    }
    fn disk(&self) -> &Disk {
        &self.disk
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::swizzling::node::build_tree;
    use crate::swizzling::tree::get;

    #[test]
    fn a_fully_cached_tree_swizzles_every_path_once() {
        let (disk, root) = build_tree(2000);
        let pages = disk.pages.len();
        let mut p = SwizzlePool::new(disk, root, pages + 8, 0.1);
        for round in 0..2 {
            for k in 0..2000 {
                assert_eq!(get(&mut p, k * 2), Some(k * 10));
            }
            p.check_invariants();
            assert_eq!(
                p.stats().misses,
                pages as u64,
                "round {round}: every page read once"
            );
        }
        assert_eq!(
            p.stats().hash_lookups,
            pages as u64 - 1,
            "only first touches, and never the root"
        );
    }

    #[test]
    fn a_tiny_pool_evicts_and_rescues_but_keeps_its_invariants() {
        let (disk, root) = build_tree(3000);
        let mut p = SwizzlePool::new(disk, root, 10, 0.3);
        for i in 0..3000u64 {
            let k = (i * 7919) % 3000;
            assert_eq!(get(&mut p, k * 2), Some(k * 10));
            p.check_invariants();
        }
        assert!(p.stats().evictions > 0);
    }
}

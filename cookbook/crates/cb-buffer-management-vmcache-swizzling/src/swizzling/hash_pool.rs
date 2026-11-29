//! The classic baseline: a page table (hash map) lookup on EVERY node access, and a CLOCK reference bit written on
//! every hit. It never swizzles.

use std::collections::HashMap;

use crate::swizzling::node::{Disk, Node, Target};
use crate::swizzling::tree::{Pool, PoolStats};

/// Baseline: page table (hash map) on EVERY node access plus a CLOCK reference bit written on every hit.
pub struct HashPool {
    disk: Disk,
    frames: Vec<(Option<u64>, Node, bool, bool)>, // (pid, node, referenced, dirty)
    table: HashMap<u64, usize>,
    hand: usize,
    root_pid: u64,
    st: PoolStats,
}
impl HashPool {
    pub fn new(disk: Disk, root_pid: u64, capacity: usize) -> HashPool {
        let frames = (0..capacity)
            .map(|_| {
                (
                    None,
                    Node::Leaf {
                        keys: vec![],
                        vals: vec![],
                    },
                    false,
                    false,
                )
            })
            .collect();
        HashPool {
            disk,
            frames,
            table: HashMap::new(),
            hand: 0,
            root_pid,
            st: PoolStats::default(),
        }
    }
    fn fix(&mut self, pid: u64, keep: Option<usize>) -> usize {
        self.st.node_accesses += 1;
        self.st.hash_lookups += 1;
        if let Some(&f) = self.table.get(&pid) {
            self.frames[f].2 = true;
            return f;
        }
        self.st.misses += 1;
        let f = loop {
            let f = self.hand;
            self.hand = (self.hand + 1) % self.frames.len();
            if Some(f) == keep {
                continue;
            }
            if self.frames[f].0.is_some() && std::mem::take(&mut self.frames[f].2) {
                continue; // referenced: second chance
            }
            break f;
        };
        if let Some(old) = self.frames[f].0 {
            if self.frames[f].3 {
                self.disk.write(old, &self.frames[f].1);
            }
            self.table.remove(&old);
            self.st.evictions += 1;
        }
        self.frames[f] = (Some(pid), self.disk.read(pid), true, false);
        self.table.insert(pid, f);
        f
    }
}
impl Pool for HashPool {
    fn root(&mut self) -> usize {
        self.fix(self.root_pid, None)
    }
    fn child(&mut self, parent: usize, slot: usize) -> usize {
        let Node::Inner { children, .. } = &self.frames[parent].1 else {
            unreachable!()
        };
        let Target::Page(pid) = children[slot].get() else {
            unreachable!("this pool never swizzles")
        };
        self.fix(pid, Some(parent))
    }
    fn node(&mut self, f: usize) -> &mut Node {
        &mut self.frames[f].1
    }
    fn mark_dirty(&mut self, f: usize) {
        self.frames[f].3 = true;
    }
    fn flush(&mut self) {
        for f in &mut self.frames {
            if let (Some(pid), true) = (f.0, f.3) {
                self.disk.write(pid, &f.1);
                f.3 = false;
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
    fn every_node_access_is_a_hash_lookup() {
        let (disk, root) = build_tree(5000);
        let mut p = HashPool::new(disk, root, 16);
        for k in 0..100 {
            get(&mut p, k * 2);
        }
        let s = p.stats();
        assert_eq!(s.hash_lookups, s.node_accesses);
        assert_eq!(s.swizzles, 0, "this pool never swizzles");
    }

    #[test]
    fn a_dirty_page_is_written_back_when_evicted() {
        let (disk, root) = build_tree(5000);
        let mut p = HashPool::new(disk, root, 4);
        assert!(crate::swizzling::tree::update(&mut p, 0, 99));
        for k in (0..5000).step_by(64) {
            get(&mut p, k * 2);
        }
        assert!(p.disk().writes >= 1);
        assert_eq!(
            get(&mut p, 0),
            Some(99),
            "the write-back survived the reload"
        );
    }
}

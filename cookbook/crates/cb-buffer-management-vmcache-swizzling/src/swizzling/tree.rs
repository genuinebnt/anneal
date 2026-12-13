//! The tree operations, written once for both pools.
//!
//! The [`Pool`] trait is the only thing the two pools differ in: how a child swip is turned into a frame. There are no
//! sibling pointers (a page may have only ONE referencing swip), so [`scan`] re-descends from the root, starting at the
//! upper fence key [`find_leaf`] returns.

use crate::swizzling::node::{Disk, Node};

/// What a pool counted: node accesses, hash-table lookups, misses (disk reads), evictions, cooling rescues, swizzles.
#[derive(Default, Clone, Copy, Debug)]
pub struct PoolStats {
    pub node_accesses: u64,
    pub hash_lookups: u64,
    pub(crate) misses: u64,
    pub(crate) evictions: u64,
    pub(crate) rescues: u64,
    pub(crate) swizzles: u64,
}

/// The two pools differ only in how a swip is turned into a frame; the tree code is shared.
pub trait Pool {
    fn root(&mut self) -> usize;
    /// Resolve child `slot` of the resident inner node in frame `parent`.
    fn child(&mut self, parent: usize, slot: usize) -> usize;
    fn node(&mut self, f: usize) -> &mut Node;
    fn mark_dirty(&mut self, f: usize);
    fn flush(&mut self);
    fn stats(&self) -> PoolStats;
    fn disk(&self) -> &Disk;
}

/// Descend to the leaf that covers `key`. Also returns the smallest key of the NEXT leaf (the upper fence), which replaces
/// sibling pointers in range scans.
fn find_leaf(p: &mut dyn Pool, key: u64) -> (usize, Option<u64>) {
    let mut f = p.root();
    let mut fence_key = None;
    loop {
        let slot = match p.node(f) {
            Node::Leaf { .. } => return (f, fence_key),
            Node::Inner { keys, .. } => {
                let slot = keys.partition_point(|&k| k <= key);
                if slot < keys.len() {
                    fence_key = Some(keys[slot]); // deeper levels give tighter fences
                }
                slot
            }
        };
        f = p.child(f, slot);
    }
}
pub fn get(p: &mut dyn Pool, key: u64) -> Option<u64> {
    let (f, _) = find_leaf(p, key);
    let Node::Leaf { keys, vals } = p.node(f) else {
        unreachable!()
    };
    keys.binary_search(&key).ok().map(|i| vals[i])
}
pub fn update(p: &mut dyn Pool, key: u64, v: u64) -> bool {
    let (f, _) = find_leaf(p, key);
    let Node::Leaf { keys, vals } = p.node(f) else {
        unreachable!()
    };
    let Ok(i) = keys.binary_search(&key) else {
        return false;
    };
    vals[i] = v;
    p.mark_dirty(f);
    true
}
pub fn scan(p: &mut dyn Pool, from: u64, limit: usize) -> Vec<(u64, u64)> {
    let mut out = vec![];
    let mut start = from;
    loop {
        let (f, next) = find_leaf(p, start);
        let Node::Leaf { keys, vals } = p.node(f) else {
            unreachable!()
        };
        let i = keys.partition_point(|&k| k < start);
        out.extend(
            keys[i..]
                .iter()
                .copied()
                .zip(vals[i..].iter().copied())
                .take(limit - out.len()),
        );
        match next {
            Some(n) if out.len() < limit => start = n, // re-descend from the root
            _ => return out,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::swizzling::hash_pool::HashPool;
    use crate::swizzling::node::build_tree;

    #[test]
    fn get_update_and_scan_across_leaves() {
        let (disk, root) = build_tree(1000);
        let mut p = HashPool::new(disk, root, 64);
        assert_eq!(get(&mut p, 500), Some(2500));
        assert_eq!(get(&mut p, 501), None, "odd keys are never present");
        assert!(update(&mut p, 500, 7) && !update(&mut p, 501, 7));
        assert_eq!(get(&mut p, 500), Some(7));
        let got = scan(&mut p, 60, 40); // starts in the first leaf, ends in the second
        assert_eq!(got.len(), 40);
        assert_eq!((got[0], got[39]), ((60, 300), (138, 690)));
    }

    #[test]
    fn find_leaf_returns_the_next_leaf_as_the_fence() {
        let (disk, root) = build_tree(1000);
        let mut p = HashPool::new(disk, root, 64);
        assert_eq!(
            find_leaf(&mut p, 10).1,
            Some(64),
            "the second leaf starts at key 2 * 32"
        );
        assert_eq!(
            find_leaf(&mut p, 1998).1,
            None,
            "the last leaf has no fence"
        );
    }
}

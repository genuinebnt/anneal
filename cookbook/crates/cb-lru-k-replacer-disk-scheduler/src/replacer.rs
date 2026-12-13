//! The LRU-K replacer. It remembers the last K access timestamps of every frame and evicts the evictable frame with the
//! largest backward K-distance. Frames with fewer than K accesses are +infinity and go first, oldest first access first,
//! which is what makes a one-off scan unable to push out pages that were reused.

use std::collections::{HashMap, VecDeque};
struct Node {
    history: VecDeque<u64>, // at most K timestamps, oldest first
    evictable: bool,
}

/// LRU-K over frame numbers. Only frames marked evictable can be chosen.
pub struct LruKReplacer {
    pub(crate) k: usize,
    now: u64,
    nodes: HashMap<usize, Node>,
    evictable: usize,
}

impl LruKReplacer {
    pub fn new(k: usize) -> Self {
        LruKReplacer {
            k,
            now: 0,
            nodes: HashMap::new(),
            evictable: 0,
        }
    }
    pub fn record_access(&mut self, f: usize) {
        self.now += 1;
        let (k, now) = (self.k, self.now);
        let n = self.nodes.entry(f).or_insert_with(|| Node {
            history: VecDeque::new(),
            evictable: false,
        });
        n.history.push_back(now);
        if n.history.len() > k {
            n.history.pop_front();
        }
    }
    pub fn set_evictable(&mut self, f: usize, e: bool) {
        if let Some(n) = self.nodes.get_mut(&f)
            && n.evictable != e
        {
            n.evictable = e;
            if e {
                self.evictable += 1
            } else {
                self.evictable -= 1
            }
        }
    }
    /// Smallest key loses: (has K accesses?, front timestamp). Front is the K-th most recent access when the
    /// frame has K of them (largest backward distance == smallest timestamp) and the first access otherwise.
    pub fn evict(&mut self) -> Option<usize> {
        let k = self.k;
        let victim = self
            .nodes
            .iter()
            .filter(|(_, n)| n.evictable)
            .min_by_key(|(_, n)| (n.history.len() >= k, n.history[0]))
            .map(|(&f, _)| f)?;
        self.nodes.remove(&victim);
        self.evictable -= 1;
        Some(victim)
    }
    pub fn remove(&mut self, f: usize) {
        if let Some(n) = self.nodes.get(&f) {
            assert!(n.evictable, "cannot remove a pinned frame");
            self.nodes.remove(&f);
            self.evictable -= 1;
        }
    }
    /// How many frames are evictable.
    pub fn size(&self) -> usize {
        self.evictable
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(r: &mut LruKReplacer, frames: &[usize]) {
        for &f in frames {
            r.record_access(f);
            r.set_evictable(f, true);
        }
    }

    #[test]
    fn with_k_1_it_is_plain_lru() {
        let mut r = LruKReplacer::new(1);
        touch(&mut r, &[1, 2, 3, 1]);
        assert_eq!(r.evict(), Some(2), "least recently used");
        assert_eq!(r.evict(), Some(3));
    }

    #[test]
    fn a_scan_cannot_push_out_a_reused_frame() {
        let mut r = LruKReplacer::new(2);
        touch(&mut r, &[1, 1]); // reused: two accesses
        touch(&mut r, &[10, 11, 12]); // a scan: one access each, all after frame 1's
        assert_eq!(r.evict(), Some(10));
        assert_eq!(r.evict(), Some(11));
        assert_eq!(r.evict(), Some(12));
        assert_eq!(r.evict(), Some(1), "the reused frame goes last");
    }

    #[test]
    fn a_pinned_frame_is_never_chosen() {
        let mut r = LruKReplacer::new(2);
        touch(&mut r, &[1, 2]);
        r.set_evictable(1, false);
        assert_eq!(r.size(), 1);
        assert_eq!(r.evict(), Some(2));
        assert_eq!(r.evict(), None);
    }
}

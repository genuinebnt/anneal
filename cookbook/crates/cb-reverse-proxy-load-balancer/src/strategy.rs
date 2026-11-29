//! Load-balancing strategies behind one trait: round robin, least connections, smooth weighted round robin (as in
//! nginx), and consistent hashing with virtual nodes. A strategy sees one [`View`] per backend and picks among the
//! eligible ones.

use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering::SeqCst},
};

#[derive(Clone, Debug)]
pub(crate) struct View {
    pub(crate) idx: usize,
    pub(crate) weight: u32,
    pub(crate) active: u32,
    pub(crate) ok: bool,
}
pub(crate) trait Strategy: Send + Sync {
    /// `key` is a stickiness key (user id / client ip); `ok` marks eligible backends (healthy, not excluded).
    fn pick(&self, key: &str, v: &[View]) -> Option<usize>;
}
pub(crate) struct RoundRobin(pub(crate) AtomicUsize);
impl Strategy for RoundRobin {
    fn pick(&self, _: &str, v: &[View]) -> Option<usize> {
        let s = self.0.load(SeqCst);
        let j = (0..v.len()).map(|i| (s + i) % v.len()).find(|j| v[*j].ok)?;
        self.0.store(j + 1, SeqCst); // continue AFTER the one we picked, so skipping a dead node does not double up its neighbour
        Some(j)
    }
}
pub(crate) struct LeastConn;
impl Strategy for LeastConn {
    fn pick(&self, _: &str, v: &[View]) -> Option<usize> {
        v.iter()
            .filter(|b| b.ok)
            .min_by_key(|b| (b.active, b.idx))
            .map(|b| b.idx)
    }
}
/// nginx "smooth weighted round robin": no long bursts on the heaviest backend.
pub(crate) struct Weighted(pub(crate) Mutex<Vec<i64>>);
impl Strategy for Weighted {
    fn pick(&self, _: &str, v: &[View]) -> Option<usize> {
        let mut cur = self.0.lock().unwrap();
        cur.resize(v.len(), 0);
        let total: i64 = v.iter().filter(|b| b.ok).map(|b| b.weight as i64).sum();
        for b in v.iter().filter(|b| b.ok) {
            cur[b.idx] += b.weight as i64;
        }
        let best = v
            .iter()
            .filter(|b| b.ok)
            .max_by_key(|b| (cur[b.idx], std::cmp::Reverse(b.idx)))?
            .idx;
        cur[best] -= total;
        Some(best)
    }
}
pub(crate) fn hash64(s: &str) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for b in s.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58476d1ce4e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d049bb133111eb);
    h ^ (h >> 31) // splitmix finalizer: FNV alone clusters similar keys
}
pub(crate) struct ConsistentHash {
    ring: Vec<(u64, usize)>,
}
impl ConsistentHash {
    pub(crate) fn new(names: &[&str], vnodes: usize) -> Self {
        let mut ring: Vec<_> = names
            .iter()
            .enumerate()
            .flat_map(|(i, n)| (0..vnodes).map(move |v| (hash64(&format!("{n}#{v}")), i)))
            .collect();
        ring.sort();
        ConsistentHash { ring }
    }
}
impl Strategy for ConsistentHash {
    fn pick(&self, key: &str, v: &[View]) -> Option<usize> {
        let start = self.ring.partition_point(|p| p.0 < hash64(key));
        (0..self.ring.len())
            .map(|i| self.ring[(start + i) % self.ring.len()].1)
            .find(|j| v[*j].ok) // walk clockwise past dead nodes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn views(ok: [bool; 3], weights: [u32; 3], active: [u32; 3]) -> Vec<View> {
        (0..3)
            .map(|i| View {
                idx: i,
                weight: weights[i],
                active: active[i],
                ok: ok[i],
            })
            .collect()
    }

    #[test]
    fn round_robin_skips_a_dead_backend_without_doubling_its_neighbour() {
        let rr = RoundRobin(AtomicUsize::new(0));
        let v = views([true, false, true], [1; 3], [0; 3]);
        let picks: Vec<usize> = (0..6).map(|_| rr.pick("", &v).unwrap()).collect();
        assert_eq!(picks, [0, 2, 0, 2, 0, 2]);
        assert_eq!(rr.pick("", &views([false; 3], [1; 3], [0; 3])), None);
    }

    #[test]
    fn smooth_weighted_spreads_the_light_backends_through_the_cycle() {
        let w = Weighted(Mutex::new(vec![]));
        let v = views([true; 3], [5, 1, 1], [0; 3]);
        let picks: Vec<usize> = (0..7).map(|_| w.pick("", &v).unwrap()).collect();
        assert_eq!(picks, [0, 0, 1, 0, 2, 0, 0], "nginx's sequence for 5:1:1");
    }

    #[test]
    fn least_connections_breaks_ties_by_index() {
        assert_eq!(
            LeastConn.pick("", &views([true; 3], [1; 3], [2, 1, 1])),
            Some(1)
        );
        assert_eq!(
            LeastConn.pick("", &views([true, false, true], [1; 3], [2, 0, 3])),
            Some(0)
        );
    }

    #[test]
    fn consistent_hash_walks_clockwise_past_a_dead_backend() {
        let ch = ConsistentHash::new(&["b1", "b2", "b3"], 50);
        let all = views([true; 3], [1; 3], [0; 3]);
        for k in ["alice", "bob", "carol", "dave"] {
            let owner = ch.pick(k, &all).unwrap();
            assert_eq!(ch.pick(k, &all), Some(owner), "sticky");
            let mut ok = [true; 3];
            ok[owner] = false;
            let next = ch.pick(k, &views(ok, [1; 3], [0; 3])).unwrap();
            assert_ne!(next, owner);
        }
    }
}

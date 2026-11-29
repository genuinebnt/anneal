//! The machinery both parts share. All randomness comes from one seeded xorshift, so a seed replays a schedule
//! exactly. `Sched<E>` is a time-ordered event queue plus a lossy wire: drops, duplicates, random delays (which reorder
//! messages for free), blocked links and stragglers.

use std::collections::{BTreeMap, BTreeSet};
pub(crate) struct Rng(u64);
impl Rng {
    pub(crate) fn new(seed: u64) -> Rng {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        (0..4).for_each(|_| {
            r.next();
        });
        r
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        (self.next() >> 11) % n
    }
    pub(crate) fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.below(hi - lo)
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Net {
    drop: u64,
    dup: u64,
    lo: u64,
    hi: u64,
    spike: u64,
}
pub(crate) const LOSSY: Net = Net {
    drop: 15,
    dup: 10,
    lo: 1,
    hi: 30,
    spike: 10,
};
pub(crate) const CALM: Net = Net {
    drop: 0,
    dup: 0,
    lo: 5,
    hi: 20,
    spike: 0,
};

/// A time-ordered event queue plus a lossy wire. Reordering comes for free from random per-copy delays.
pub(crate) struct Sched<E> {
    pub(crate) now: u64,
    seq: u64,
    q: BTreeMap<(u64, u64), E>,
    pub(crate) rng: Rng,
    pub(crate) net: Net,
    /// Directed links that silently drop everything (used to script exact partial-failure scenarios).
    pub(crate) blocked: BTreeSet<(usize, usize)>,
    /// Extra one-way latency per endpoint (an asymmetric topology; empty = none).
    extra: Vec<u64>,
    sent: u64,
}

impl<E> Sched<E> {
    pub(crate) fn new(seed: u64, net: Net) -> Self {
        Sched {
            now: 0,
            seq: 0,
            q: BTreeMap::new(),
            rng: Rng::new(seed),
            net,
            blocked: BTreeSet::new(),
            extra: vec![],
            sent: 0,
        }
    }
    pub(crate) fn at(&mut self, t: u64, e: E) {
        self.seq += 1;
        self.q.insert((t, self.seq), e);
    }
    pub(crate) fn pop_until(&mut self, limit: u64) -> Option<E> {
        if self.q.first_key_value()?.0.0 > limit {
            return None;
        }
        let ((t, _), e) = self.q.pop_first()?;
        self.now = t;
        Some(e)
    }
    pub(crate) fn transmit(&mut self, from: usize, to: usize, mk: impl Fn() -> E) {
        self.sent += 1;
        if self.blocked.contains(&(from, to)) || self.rng.chance(self.net.drop) {
            return;
        }
        let copies = 1 + self.rng.chance(self.net.dup) as usize;
        for _ in 0..copies {
            let n = self.net;
            let mut d = if n.hi > n.lo {
                self.rng.range(n.lo, n.hi)
            } else {
                n.lo
            };
            d += self.extra.get(from).unwrap_or(&0) + self.extra.get(to).unwrap_or(&0);
            if self.rng.chance(n.spike) {
                d += self.rng.range(50, 200);
            }
            self.at(self.now + d, mk());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deliveries(seed: u64) -> Vec<(u64, u32)> {
        let mut s: Sched<u32> = Sched::new(seed, LOSSY);
        for i in 0..50 {
            s.transmit(0, 1, || i);
        }
        std::iter::from_fn(|| s.pop_until(u64::MAX).map(|e| (s.now, e))).collect()
    }

    #[test]
    fn one_seed_gives_one_delivery_order() {
        assert_eq!(deliveries(4), deliveries(4));
        assert_ne!(deliveries(4), deliveries(5));
    }

    #[test]
    fn a_blocked_link_drops_everything_one_way_only() {
        let mut s: Sched<&str> = Sched::new(1, CALM);
        s.blocked.insert((0, 1));
        s.transmit(0, 1, || "lost");
        s.transmit(1, 0, || "kept");
        assert_eq!(s.pop_until(u64::MAX), Some("kept"));
        assert_eq!(s.pop_until(u64::MAX), None);
        assert_eq!(s.sent, 2);
    }
}

//! The replacer against a brute-force oracle that keeps the full history and recomputes the backward K-distance from
//! its definition, for K = 1, 2 and 3, and one hand-checked textbook case.

use std::collections::HashMap;

use crate::checks::Rng;
use crate::replacer::LruKReplacer;

/// Brute force: keeps the FULL history and recomputes backward k-distance from the definition.
struct Oracle {
    k: usize,
    now: u64,
    hist: HashMap<usize, (Vec<u64>, bool)>,
}

impl Oracle {
    fn record_access(&mut self, f: usize) {
        self.now += 1;
        self.hist
            .entry(f)
            .or_insert((Vec::new(), false))
            .0
            .push(self.now);
    }
    fn set_evictable(&mut self, f: usize, e: bool) {
        if let Some(h) = self.hist.get_mut(&f) {
            h.1 = e;
        }
    }
    fn evict(&mut self) -> Option<usize> {
        let cands: Vec<usize> = self
            .hist
            .iter()
            .filter(|(_, h)| h.1)
            .map(|(&f, _)| f)
            .collect();
        let inf: Vec<usize> = cands
            .iter()
            .copied()
            .filter(|f| self.hist[f].0.len() < self.k)
            .collect();
        let victim = if !inf.is_empty() {
            *inf.iter().min_by_key(|f| self.hist[f].0[0]).unwrap() // earliest first access
        } else {
            *cands.iter().max_by_key(|f| {
                let h = &self.hist[f].0;
                self.now - h[h.len() - self.k] // backward k-distance
            })?
        };
        self.hist.remove(&victim);
        Some(victim)
    }
    fn remove(&mut self, f: usize) {
        self.hist.remove(&f);
    }
    fn size(&self) -> usize {
        self.hist.values().filter(|h| h.1).count()
    }
}

/// 20 000 random operations for K = 1, 2 and 3 against the oracle, then the textbook case.
pub fn check_replacer() {
    for k in 1..=3 {
        let mut rng = Rng(0xabcd + k as u64);
        let (mut a, mut o) = (
            LruKReplacer::new(k),
            Oracle {
                k,
                now: 0,
                hist: HashMap::new(),
            },
        );
        let mut evictions = 0;
        for _ in 0..20_000 {
            let f = rng.below(12);
            match rng.below(10) {
                0..=4 => {
                    a.record_access(f);
                    o.record_access(f);
                }
                5..=6 => {
                    let e = rng.below(2) == 0;
                    a.set_evictable(f, e);
                    o.set_evictable(f, e);
                }
                7..=8 => {
                    let (x, y) = (a.evict(), o.evict());
                    assert_eq!(x, y, "K={k}: evict disagrees");
                    evictions += x.is_some() as u32;
                }
                _ => {
                    if o.hist.get(&f).is_some_and(|h| h.1) {
                        a.remove(f);
                        o.remove(f);
                    }
                }
            }
            assert_eq!(a.size(), o.size());
        }
        assert!(evictions > 500);
        println!(
            "replacer K={k}: 20000 random ops match the brute-force oracle ({evictions} evictions)"
        );
    }
    // Hand-checked textbook case: frame 1 has 2 accesses, frames 2 and 3 have one each.
    let mut r = LruKReplacer::new(2);
    for f in [1, 2, 3, 1] {
        r.record_access(f);
    }
    (1..=3).for_each(|f| r.set_evictable(f, true));
    assert_eq!(
        r.evict(),
        Some(2),
        "+inf frames go first, earliest first access first"
    );
    assert_eq!(r.evict(), Some(3));
    assert_eq!(r.evict(), Some(1));
    assert_eq!(r.evict(), None);
}

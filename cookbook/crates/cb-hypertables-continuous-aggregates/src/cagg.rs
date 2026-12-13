//! The continuous aggregate: a materialised rollup per (bucket, device) below a WATERMARK, an INVALIDATION LOG for
//! writes below it, and `refresh` to re-materialise. A `RealTime` read adds the raw tail on the fly and is stale only
//! in buckets with pending invalidations; a `Fresh` read recomputes those too.

use std::collections::BTreeMap;

use crate::hypertable::Hypertable;
use crate::rows::{Buckets, NEG, accumulate, time_bucket};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Mode {
    RealTime,
    Fresh,
}
#[derive(Default, Debug)]
pub(crate) struct CaggStats {
    pub(crate) invalidations: u64,
    pub(crate) rematerialised_ranges: u64,
    refreshes: u64,
}
pub(crate) struct Cagg {
    pub(crate) w: i64,
    mat: Buckets,
    pub(crate) wm: i64, // buckets starting below this are materialised
    pub(crate) pending: Vec<(i64, i64)>, // bucket-aligned half-open ranges awaiting re-materialisation
    pub(crate) stats: CaggStats,
}
impl Cagg {
    pub(crate) fn new(w: i64) -> Self {
        Cagg {
            w,
            mat: BTreeMap::new(),
            wm: NEG,
            pending: vec![],
            stats: CaggStats::default(),
        }
    }
    fn compute(&self, ht: &mut Hypertable, lo: i64, hi: i64, dev: Option<u32>) -> Buckets {
        let mut b = Buckets::new();
        for r in ht.scan(lo, hi, dev) {
            accumulate(&mut b, self.w, &r);
        }
        b
    }
    /// Record that raw rows in the time range [lo, hi_incl] changed. Only the already-materialised part (< wm) needs logging.
    pub(crate) fn invalidate(&mut self, lo: i64, hi_incl: i64) {
        let hi_incl = hi_incl.min(self.wm - 1);
        if lo > hi_incl {
            return;
        }
        self.pending.push((
            time_bucket(self.w, lo),
            time_bucket(self.w, hi_incl) + self.w,
        ));
        self.stats.invalidations += 1;
    }
    pub(crate) fn merged_pending(&self) -> Vec<(i64, i64)> {
        let mut v = self.pending.clone();
        v.sort();
        let mut out: Vec<(i64, i64)> = vec![];
        for (a, b) in v {
            match out.last_mut() {
                Some(l) if a <= l.1 => l.1 = l.1.max(b),
                _ => out.push((a, b)),
            }
        }
        out
    }
    /// Re-materialise invalidated ranges, then extend the watermark to `end` (rounded down to a bucket boundary).
    pub(crate) fn refresh(&mut self, ht: &mut Hypertable, end: i64) {
        self.stats.refreshes += 1;
        let lo_limit = ht.floor;
        for (a, b) in self.merged_pending() {
            self.rematerialise(ht, a.max(lo_limit), b);
        }
        self.pending.clear();
        let new_wm = time_bucket(self.w, end);
        if new_wm > self.wm {
            let from = self.wm.max(lo_limit);
            self.rematerialise(ht, from, new_wm);
            self.wm = new_wm;
        }
    }
    fn rematerialise(&mut self, ht: &mut Hypertable, lo: i64, hi: i64) {
        if lo >= hi {
            return;
        }
        self.stats.rematerialised_ranges += 1;
        let keys: Vec<_> = self.mat.range((lo, 0)..(hi, 0)).map(|(k, _)| *k).collect();
        keys.iter().for_each(|k| {
            self.mat.remove(k);
        });
        let fresh = self.compute(ht, lo, hi, None);
        self.mat.extend(fresh);
    }
    /// Read buckets with start in [lo, hi) (both multiples of w).
    pub(crate) fn read(
        &self,
        ht: &mut Hypertable,
        lo: i64,
        hi: i64,
        dev: Option<u32>,
        mode: Mode,
    ) -> Buckets {
        assert!(lo.rem_euclid(self.w) == 0 && hi.rem_euclid(self.w) == 0);
        let keep = |k: &(i64, u32)| dev.is_none_or(|d| d == k.1);
        let upto = hi.min(self.wm);
        let mut out: Buckets = if lo < upto {
            self.mat
                .range((lo, 0)..(upto, 0))
                .filter(|(k, _)| keep(k))
                .map(|(k, v)| (*k, *v))
                .collect()
        } else {
            Buckets::new()
        };
        if mode == Mode::Fresh {
            for (a, b) in self.merged_pending() {
                let (a, b) = (a.max(lo).max(ht.floor), b.min(hi).min(self.wm));
                if a < b {
                    out.retain(|k, _| k.0 < a || k.0 >= b);
                    out.extend(self.compute(ht, a, b, dev));
                }
            }
        }
        let tail_lo = lo.max(self.wm);
        if tail_lo < hi {
            out.extend(self.compute(ht, tail_lo.max(ht.floor), hi, dev)); // real-time part: raw rows above the watermark
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_invalidations_merge_and_the_tail_needs_none() {
        let mut c = Cagg::new(10);
        c.wm = 100;
        c.invalidate(12, 15);
        c.invalidate(18, 31);
        c.invalidate(70, 70);
        c.invalidate(100, 140);
        assert_eq!(c.merged_pending(), vec![(10, 40), (70, 80)]);
        assert_eq!(c.stats.invalidations, 3);
    }
}

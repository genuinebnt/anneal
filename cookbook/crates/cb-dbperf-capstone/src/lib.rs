//! Three engine steps added on top of the workbench versions. Each returns the same `Out` as the workbench oracle.

use dbperf_workbench::data::{Customers, Orders, REGIONS};
use dbperf_workbench::query::{Flat, Out};
use std::sync::atomic::{AtomicUsize, Ordering::*};

const SINK: usize = REGIONS; // orphan rows are accumulated here and never reported

/// Customer id to region. A direct array when ids are bounded and not too sparse (one load, no hash, no probe loop),
/// the flat hash table from the workbench otherwise.
pub enum RegionMap {
    Direct(Vec<u8>),
    Hash(Flat),
}

impl RegionMap {
    pub fn build(rows: &[(u32, u8)]) -> RegionMap {
        let max = rows.iter().map(|r| r.0).max().unwrap_or(0) as usize;
        if max <= rows.len() * 8 + 1024 {
            let mut m = vec![SINK as u8; max + 1];
            for &(k, r) in rows {
                m[k as usize] = r;
            }
            RegionMap::Direct(m)
        } else {
            RegionMap::Hash(Flat::build(rows))
        }
    }

    #[inline(always)]
    pub fn region(&self, cust: u32) -> usize {
        match self {
            RegionMap::Direct(m) => m.get(cust as usize).copied().unwrap_or(SINK as u8) as usize,
            RegionMap::Hash(f) => f.get(cust).map_or(SINK, |r| r as usize),
        }
    }

    pub fn is_direct(&self) -> bool {
        matches!(self, RegionMap::Direct(_))
    }
}

#[derive(Clone, Copy)]
struct Acc {
    sums: [u64; REGIONS + 1],
    counts: [u64; REGIONS + 1],
}

impl Acc {
    fn new() -> Acc {
        Acc { sums: [0; REGIONS + 1], counts: [0; REGIONS + 1] }
    }
    fn merge(&mut self, o: &Acc) {
        for r in 0..=REGIONS {
            self.sums[r] += o.sums[r];
            self.counts[r] += o.counts[r];
        }
    }
    fn out(&self) -> Out {
        (0..REGIONS).filter(|&r| self.counts[r] > 0).map(|r| (r as u8, self.sums[r])).collect()
    }
}

/// E3: the workbench's selection-vector pipeline, but with the direct-array join.
pub fn e3_direct_join(o: &Orders, c: &Customers, lo: u32, hi: u32) -> Out {
    let map = RegionMap::build(&c.rows);
    let mut sel: Vec<u32> = Vec::with_capacity(o.day.len() / 4);
    for (i, &d) in o.day.iter().enumerate() {
        if d >= lo && d < hi {
            sel.push(i as u32);
        }
    }
    let mut acc = Acc::new();
    for &i in &sel {
        let i = i as usize;
        let r = map.region(o.cust[i]);
        if r != SINK {
            acc.sums[r] += o.qty[i] as u64 * o.price[i] as u64;
            acc.counts[r] += 1;
        }
    }
    acc.out()
}

#[inline(always)]
fn pass(o: &Orders, map: &RegionMap, lo: u32, hi: u32, from: usize, to: usize, acc: &mut Acc) {
    let (day, cust, qty, price) = (&o.day[from..to], &o.cust[from..to], &o.qty[from..to], &o.price[from..to]);
    for i in 0..day.len() {
        let q = ((day[i] >= lo) & (day[i] < hi)) as u64; // 0 or 1: no branch on the filter
        let r = map.region(cust[i]); // an orphan lands in the sink slot
        acc.sums[r] += q * (qty[i] as u64 * price[i] as u64);
        acc.counts[r] += q;
    }
}

/// E4: filter, join and aggregate in one pass with no branch on the data: the filter result is multiplied in.
pub fn e4_predicated(o: &Orders, c: &Customers, lo: u32, hi: u32) -> Out {
    let map = RegionMap::build(&c.rows);
    let mut acc = Acc::new();
    pass(o, &map, lo, hi, 0, o.day.len(), &mut acc);
    acc.out()
}

/// The ablation for E4: the same single pass and the same direct array, but with `if` on the filter and the join, as the
/// workbench's fused loop has. If this is as slow as `v3_fused`, branches are the reason E4 wins, not the array.
pub fn e4b_branchy(o: &Orders, c: &Customers, lo: u32, hi: u32) -> Out {
    let map = RegionMap::build(&c.rows);
    let mut acc = Acc::new();
    for i in 0..o.day.len() {
        let d = o.day[i];
        if d >= lo && d < hi {
            let r = map.region(o.cust[i]);
            if r != SINK {
                acc.sums[r] += o.qty[i] as u64 * o.price[i] as u64;
                acc.counts[r] += 1;
            }
        }
    }
    acc.out()
}

/// E5: E4 on `threads` threads. Morsels of `morsel` rows are handed out through one atomic counter, so a slow thread takes fewer.
pub fn e5_parallel(o: &Orders, c: &Customers, lo: u32, hi: u32, threads: usize, morsel: usize) -> Out {
    let map = RegionMap::build(&c.rows);
    let n = o.day.len();
    let morsel = morsel.max(1);
    let next = AtomicUsize::new(0);
    let parts: Vec<Acc> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..threads.max(1))
            .map(|_| {
                let (map, next) = (&map, &next);
                s.spawn(move || {
                    let mut acc = Acc::new();
                    loop {
                        let from = next.fetch_add(morsel, Relaxed);
                        if from >= n {
                            break acc;
                        }
                        pass(o, map, lo, hi, from, (from + morsel).min(n), &mut acc);
                    }
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut total = Acc::new();
    for p in &parts {
        total.merge(p);
    }
    total.out()
}

//! Scan resistance: a table scan reads every page once and should not push the hot set out of the pool. PostgreSQL gives a
//! sequential scan a small private ring of buffers (`BAS_BULKREAD`, 256 KB in the source) so scan pages recycle among
//! themselves. Counted, not timed: the result is a hit rate, which is exact and the same on every machine.

use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Result {
    pub hot_hits: u64,
    pub hot_accesses: u64,
}

impl Result {
    pub fn hot_hit_rate(&self) -> f64 {
        self.hot_hits as f64 / self.hot_accesses as f64
    }
}

/// A clock pool of `cap` frames. Hot pages are `0..hot`, scan pages are `1_000_000..` (each used once). Every `period`
/// scan pages, the whole hot set is touched once (a query that revisits its working set). With `ring = Some(r)` scan pages
/// use a private ring of `r` frames and never enter the clock pool.
pub fn simulate(cap: usize, hot: usize, scan_pages: usize, period: usize, ring: Option<usize>) -> Result {
    let mut resident: HashMap<usize, bool> = HashMap::new(); // page -> referenced
    let mut order: Vec<usize> = Vec::new(); // clock order
    let mut hand = 0usize;
    let mut ring_pages: Vec<usize> = Vec::new();
    let mut r = Result { hot_hits: 0, hot_accesses: 0 };

    let touch = |page: usize, is_hot: bool, r: &mut Result, resident: &mut HashMap<usize, bool>, order: &mut Vec<usize>, hand: &mut usize| {
        if is_hot {
            r.hot_accesses += 1;
        }
        if let Some(refd) = resident.get_mut(&page) {
            *refd = true;
            if is_hot {
                r.hot_hits += 1;
            }
            return;
        }
        if order.len() >= cap {
            loop {
                let v = order[*hand];
                if resident[&v] {
                    resident.insert(v, false);
                    *hand = (*hand + 1) % order.len();
                } else {
                    resident.remove(&v);
                    order[*hand] = page;
                    resident.insert(page, true);
                    *hand = (*hand + 1) % order.len();
                    return;
                }
            }
        } else {
            order.push(page);
            resident.insert(page, true);
        }
    };

    // Warm the hot set twice so it is resident and referenced.
    for _ in 0..2 {
        for h in 0..hot {
            touch(h, true, &mut Result { hot_hits: 0, hot_accesses: 0 }, &mut resident, &mut order, &mut hand);
        }
    }
    for i in 0..scan_pages {
        let page = 1_000_000 + i;
        match ring {
            Some(rsz) => {
                if !ring_pages.contains(&page) {
                    if ring_pages.len() >= rsz {
                        ring_pages.remove(0);
                    }
                    ring_pages.push(page);
                }
            }
            None => touch(page, false, &mut r, &mut resident, &mut order, &mut hand),
        }
        if (i + 1) % period == 0 {
            for h in 0..hot {
                touch(h, true, &mut r, &mut resident, &mut order, &mut hand);
            }
        }
    }
    r
}

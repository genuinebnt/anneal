//! Hit ratios on a scan-polluted trace: LRU, CLOCK, LRU-2 and LRU-3 as policies in a small simulation, then the real
//! buffer pool, which must reproduce the simulated LRU and LRU-2 hit counts exactly.

use std::collections::HashMap;

use crate::checks::Rng;
use crate::pool::BufferPool;
use crate::replacer::LruKReplacer;
use crate::scheduler::Disk;

/// Scan-polluted trace: half the accesses go to 20 hot pages, half walk sequentially through a big cold range.
fn scan_trace(n: usize) -> Vec<u64> {
    let mut rng = Rng(77);
    let mut scan = 100u64;
    (0..n)
        .map(|_| {
            if rng.below(2) == 0 {
                rng.below(20) as u64
            } else {
                scan += 1;
                100 + (scan - 100) % 5000
            }
        })
        .collect()
}

trait Policy {
    fn name(&self) -> String;
    fn hit(&mut self, f: usize);
    fn load(&mut self, f: usize);
    fn victim(&mut self) -> usize;
}

struct KPolicy(LruKReplacer);
impl Policy for KPolicy {
    fn name(&self) -> String {
        if self.0.k == 1 {
            "LRU".into()
        } else {
            format!("LRU-{}", self.0.k)
        }
    }
    fn hit(&mut self, f: usize) {
        self.0.record_access(f);
    }
    fn load(&mut self, f: usize) {
        self.0.record_access(f);
        self.0.set_evictable(f, true);
    }
    fn victim(&mut self) -> usize {
        self.0.evict().unwrap()
    }
}
struct ClockPolicy {
    refbit: Vec<bool>,
    hand: usize,
}

impl Policy for ClockPolicy {
    fn name(&self) -> String {
        "CLOCK".into()
    }
    fn hit(&mut self, f: usize) {
        self.refbit[f] = true;
    }
    fn load(&mut self, f: usize) {
        self.refbit[f] = true;
    }
    fn victim(&mut self) -> usize {
        loop {
            let f = self.hand;
            self.hand = (self.hand + 1) % self.refbit.len();
            if self.refbit[f] {
                self.refbit[f] = false; // second chance
            } else {
                return f;
            }
        }
    }
}

fn simulate(trace: &[u64], frames: usize, p: &mut dyn Policy) -> f64 {
    let (mut table, mut used, mut hits): (HashMap<u64, usize>, usize, u64) = (HashMap::new(), 0, 0);
    let mut owner: Vec<u64> = vec![0; frames];
    for &page in trace {
        if let Some(&f) = table.get(&page) {
            hits += 1;
            p.hit(f);
            continue;
        }
        let f = if used < frames {
            used += 1;
            used - 1
        } else {
            let f = p.victim();
            table.remove(&owner[f]);
            f
        };
        owner[f] = page;
        table.insert(page, f);
        p.load(f);
    }
    hits as f64 / trace.len() as f64
}

/// LRU-2 must clearly beat LRU on a scan-polluted trace, and the real pool must match the simulation exactly.
pub fn check_hit_ratio() {
    let trace = scan_trace(60_000);
    let frames = 30;
    let mut rows = Vec::new();
    let mut pols: Vec<Box<dyn Policy>> = vec![
        Box::new(KPolicy(LruKReplacer::new(1))),
        Box::new(ClockPolicy {
            refbit: vec![false; frames],
            hand: 0,
        }),
        Box::new(KPolicy(LruKReplacer::new(2))),
        Box::new(KPolicy(LruKReplacer::new(3))),
    ];
    println!(
        "hit ratio on a scan-polluted trace (50% hot set of 20 pages, 50% sequential scan), {frames} frames:"
    );
    for p in pols.iter_mut() {
        let r = simulate(&trace, frames, p.as_mut());
        println!("  {:<7} {:>6.2}%", p.name(), 100.0 * r);
        rows.push(r);
    }
    assert!(
        rows[2] >= rows[0],
        "LRU-2 must be at least as good as LRU on a scan-polluted workload"
    );
    assert!(
        rows[2] > rows[0] + 0.05,
        "and clearly better here: {} vs {}",
        rows[2],
        rows[0]
    );
    // The real pool (replacer + page table + disk scheduler) must reproduce the simulation's hit counts exactly.
    for (k, expect) in [(1usize, rows[0]), (2, rows[2])] {
        let disk = Disk::with_pages(6000);
        let pool = BufferPool::new(frames, k, disk, 6000);
        for &p in &trace {
            drop(pool.fetch_read(p).unwrap());
        }
        let (h, m, _) = pool.counters();
        let got = h as f64 / (h + m) as f64;
        assert!(
            (got - expect).abs() < 1e-12,
            "pool K={k}: {got} != simulated {expect}"
        );
        pool.check();
    }
    println!(
        "  (the real buffer pool with K=1 and K=2 reproduces the simulated LRU and LRU-2 hit counts exactly)"
    );
}

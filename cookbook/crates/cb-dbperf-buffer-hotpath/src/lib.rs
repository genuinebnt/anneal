//! # The buffer pool hit path
//!
//! Use case: a database serves 99 percent of page requests from memory, so the cost of "find the frame, pin it, read, unpin" is
//! paid billions of times, by every core, on the same few hot pages (the root and upper levels of every index). The question is
//! how that cost scales with cores. Four hit paths over the same frames:
//!
//! - `Global`: one mutex over a `HashMap<page, frame>`, then a per-frame pin count. The first design everyone writes.
//! - `Partitioned`: 64 `RwLock<HashMap>` partitions chosen by page id, and atomic pin counts (PostgreSQL's buffer mapping
//!   partitions work this way).
//! - `PinWord`: no hash table: a state word per page id (indexed directly, as vmcache does with a virtual-memory array), pinned
//!   with a compare-and-swap on that word.
//! - `Optimistic`: the same word is a version; a reader reads the page and checks the version did not change, writing nothing.
//!   This is the optimistic latch of LeanStore, vmcache and Umbra, and of the seqlock in `cb-atomics-lab`.
//!
//! `atomics` prices the one instruction a pin is made of. `evict` compares clock eviction one victim at a time against a batch, `scan` shows a ring buffer protecting a hot set from a
//! table scan, and `usl` fits the universal scalability law to a throughput curve.
//!
//! Correctness first: a writer thread rewrites pages (all eight header words equal the page's version), and every reader on
//! every path must see eight equal words, never a torn page.

pub mod atomics;
pub mod evict;
pub mod pools;
pub mod scan;
pub mod usl;

#[cfg(test)]
mod tests {
    use super::evict::*;
    use super::pools::*;
    use super::scan::simulate;
    use super::usl::*;
    use perf_measure::rng::Rng;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, Ordering::*};

    fn all_pools(n: usize) -> Vec<Box<dyn Pool>> {
        vec![Box::new(Global::new(n)), Box::new(Partitioned::new(n)), Box::new(PinWord::new(n)), Box::new(Optimistic::new(n))]
    }

    #[test]
    fn atomic_adds_lose_nothing() {
        use super::atomics::{run, Add};
        for kind in Add::all() {
            for shared in [true, false] {
                let (_, total) = run(kind, 4, shared, 50_000);
                if kind == Add::LoadStore && shared {
                    assert!(total <= 200_000, "{}", kind.name()); // it may lose updates: that is why it is not a pin
                } else {
                    assert_eq!(total, 200_000, "{} shared={shared}", kind.name());
                }
            }
        }
    }

    #[test]
    fn scan_page_sums_the_whole_page_for_every_path_and_page_size() {
        for words in [512, 2048] {
            let pools: Vec<Box<dyn Pool>> = vec![Box::new(Global::with_page(4, words)), Box::new(Partitioned::with_page(4, words)), Box::new(PinWord::with_page(4, words)), Box::new(Optimistic::with_page(4, words))];
            for p in pools {
                p.write_page(2, 9);
                // eight header words of value 9, every other word the page id
                assert_eq!(p.scan_page(2), 8 * 9 + (words as u64 - 8) * 2, "{} {words}", p.name());
            }
        }
    }

    #[test]
    fn single_thread_reads_see_the_last_write() {
        for p in all_pools(100) {
            assert_eq!(p.read_header(7), 0, "{}", p.name());
            p.write_page(7, 5);
            assert_eq!(p.read_header(7), 5, "{}", p.name());
            assert_eq!(p.read_header(8), 0, "{}", p.name());
        }
    }

    #[test]
    fn readers_never_see_a_torn_page_while_writers_rewrite() {
        for p in all_pools(16) {
            let stop = AtomicBool::new(false);
            let torn = std::sync::atomic::AtomicU64::new(0);
            std::thread::scope(|s| {
                let p = &*p;
                for w in 0..2u64 {
                    let stop = &stop;
                    s.spawn(move || {
                        let mut rng = Rng(w + 1);
                        let mut v = 1u64;
                        while !stop.load(Relaxed) {
                            p.write_page(rng.below(4) as usize, v);
                            v += 1;
                        }
                    });
                }
                for r in 0..3u64 {
                    let (stop, torn) = (&stop, &torn);
                    s.spawn(move || {
                        let mut rng = Rng(100 + r);
                        for _ in 0..200_000 {
                            if p.read_header(rng.below(4) as usize) == TORN {
                                torn.fetch_add(1, Relaxed);
                            }
                        }
                        let _ = stop;
                    });
                }
                std::thread::sleep(std::time::Duration::from_millis(300));
                stop.store(true, Relaxed);
            });
            assert_eq!(torn.load(Relaxed), 0, "{} produced a torn read", p.name());
        }
    }

    /// The hit path must read pages the writer did not touch without interference.
    #[test]
    fn untouched_pages_are_stable_under_load() {
        for p in all_pools(64) {
            std::thread::scope(|s| {
                let p = &*p;
                s.spawn(move || {
                    for v in 1..2000 {
                        p.write_page(3, v);
                    }
                });
                for _ in 0..3 {
                    s.spawn(move || {
                        for i in 0..50_000 {
                            assert_eq!(p.read_header(10 + i % 40), 0);
                        }
                    });
                }
            });
        }
    }

    fn run_model(batch: usize, seed: u64) {
        let mut rng = Rng(seed);
        let (disk_pages, cap) = (500usize, 40usize);
        let mut pool = EvictPool::new(cap, batch, disk_pages);
        let mut model: HashMap<usize, u64> = HashMap::new();
        for step in 0..30_000u64 {
            let pid = if rng.below(4) == 0 { rng.below(disk_pages as u64) as usize } else { rng.below(60) as usize };
            if rng.below(3) == 0 {
                pool.write(pid, step + 1);
                model.insert(pid, step + 1);
            } else {
                assert_eq!(pool.read(pid), model.get(&pid).copied().unwrap_or(0), "batch {batch} step {step} page {pid}");
            }
        }
        pool.flush();
        for pid in 0..disk_pages {
            assert_eq!(pool.disk()[pid], model.get(&pid).copied().unwrap_or(0), "disk page {pid} batch {batch}");
        }
        let s = pool.stats;
        assert_eq!(s.hits + s.misses, s.disk_reads + s.hits);
    }

    #[test]
    fn eviction_keeps_every_write_for_every_batch_size() {
        for batch in [1, 2, 3, 8, 40, 1000] {
            for seed in 1..4 {
                run_model(batch, seed);
            }
        }
    }

    #[test]
    fn batching_coalesces_write_calls() {
        // Dirty a run of neighbouring pages, then force evictions with a different range.
        let run = |batch: usize| {
            let mut p = EvictPool::new(64, batch, 10_000);
            for round in 0..20 {
                for pid in 0..64 {
                    p.write(round * 64 + pid, 1);
                }
            }
            p.stats
        };
        let (one, many) = (run(1), run(32));
        assert!(one.pages_written > 0 && many.pages_written > 0);
        assert!(many.write_calls * 4 < one.write_calls, "calls {} vs {}", one.write_calls, many.write_calls);
        assert!(many.eviction_rounds * 8 < one.eviction_rounds);
    }

    #[test]
    fn scan_ring_protects_the_hot_set() {
        let plain = simulate(200, 150, 20_000, 500, None);
        let ring = simulate(200, 150, 20_000, 500, Some(32));
        assert_eq!(plain.hot_accesses, ring.hot_accesses);
        assert!(ring.hot_hit_rate() > 0.999, "{}", ring.hot_hit_rate());
        assert!(plain.hot_hit_rate() < 0.9, "{}", plain.hot_hit_rate());
    }

    #[test]
    fn usl_recovers_known_parameters() {
        let (sigma, kappa) = (0.05, 0.002);
        let pts: Vec<(f64, f64)> = [1.0, 2.0, 4.0, 8.0, 16.0].iter().map(|&n| (n, predict(sigma, kappa, 1000.0, n))).collect();
        let (s, k) = fit(&pts).unwrap();
        assert!((s - sigma).abs() < 1e-9 && (k - kappa).abs() < 1e-9, "{s} {k}");
        let peak = peak(s, k).unwrap();
        assert!((peak - ((1.0 - sigma) / kappa).sqrt()).abs() < 1e-9);
        assert!(fit(&[(1.0, 5.0)]).is_none());
        assert_eq!(peak_none(), None);
    }

    fn peak_none() -> Option<f64> {
        peak(0.1, 0.0)
    }
}

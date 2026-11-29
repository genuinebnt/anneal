//! Skew: a workload whose first 1/16 of rows cost 100 times more, run with static slices, dynamic morsels and
//! stealing lanes. It reports wall time, how uneven the workers were, and how many morsels were stolen.

use std::thread;
use std::time::Instant;

use crate::morsels::{Morsels, StealQueues};

/// Deterministic busy-work whose cost depends on the row: the first 1/16 of the rows are 100x heavier ("hot keys").
fn row_cost(i: usize, n: usize) -> u64 {
    let rounds = if i < n / 16 { 200 } else { 2 };
    let mut x = i as u64 + 1;
    for _ in 0..rounds {
        x = x
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407)
            ^ (x >> 29);
    }
    x
}

pub(crate) struct SkewRun {
    pub(crate) result: u64,
    pub(crate) wall: f64,
    pub(crate) imbalance: f64, // max worker busy time / mean worker busy time (1.0 = perfect balance)
    pub(crate) steals: usize,
    pub(crate) morsels: usize,
}

pub(crate) fn skew_run(kind: &str, workers: usize, n: usize) -> SkewRun {
    let t0 = Instant::now();
    let stats: Vec<(u64, f64, usize, usize)> = match kind {
        "static" => thread::scope(|s| {
            let per = n.div_ceil(workers);
            let hs: Vec<_> = (0..workers)
                .map(|w| {
                    s.spawn(move || {
                        let t = Instant::now();
                        let sum = (w * per..((w + 1) * per).min(n))
                            .fold(0u64, |a, i| a.wrapping_add(row_cost(i, n)));
                        (sum, t.elapsed().as_secs_f64(), 0, 1)
                    })
                })
                .collect();
            hs.into_iter().map(|x| x.join().unwrap()).collect()
        }),
        "dynamic" => {
            let q = Morsels::new(n, 256);
            thread::scope(|s| {
                let hs: Vec<_> = (0..workers)
                    .map(|_| {
                        s.spawn(|| {
                            let (mut sum, mut cnt, t) = (0u64, 0, Instant::now());
                            while let Some(r) = q.take() {
                                cnt += 1;
                                sum = r.fold(sum, |a, i| a.wrapping_add(row_cost(i, n)));
                            }
                            (sum, t.elapsed().as_secs_f64(), 0, cnt)
                        })
                    })
                    .collect();
                hs.into_iter().map(|x| x.join().unwrap()).collect()
            })
        }
        _ => {
            let q = StealQueues::new(workers, n, 256);
            thread::scope(|s| {
                let hs: Vec<_> = (0..workers)
                    .map(|w| {
                        let q = &q;
                        s.spawn(move || {
                            let (mut sum, mut steals, mut cnt, t) = (0u64, 0, 0, Instant::now());
                            while let Some((r, stolen)) = q.take(w) {
                                cnt += 1;
                                steals += stolen as usize;
                                sum = r.fold(sum, |a, i| a.wrapping_add(row_cost(i, n)));
                            }
                            (sum, t.elapsed().as_secs_f64(), steals, cnt)
                        })
                    })
                    .collect();
                hs.into_iter().map(|x| x.join().unwrap()).collect()
            })
        }
    };
    let wall = t0.elapsed().as_secs_f64();
    let busy: Vec<f64> = stats.iter().map(|s| s.1).collect();
    let mean = busy.iter().sum::<f64>() / busy.len() as f64;
    SkewRun {
        result: stats.iter().fold(0u64, |a, s| a.wrapping_add(s.0)),
        wall,
        imbalance: busy.iter().cloned().fold(0.0, f64::max) / mean.max(1e-9),
        steals: stats.iter().map(|s| s.2).sum(),
        morsels: stats.iter().map(|s| s.3).sum(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_dispatch_kind_computes_the_same_sum_over_the_same_morsels() {
        let n = 4096;
        let base = skew_run("static", 1, n);
        let dynamic = skew_run("dynamic", 3, n);
        let steal = skew_run("steal", 3, n);
        assert_eq!((dynamic.result, steal.result), (base.result, base.result));
        assert_eq!((dynamic.morsels, steal.morsels), (n / 256, n / 256));
        assert_eq!(
            dynamic.steals, 0,
            "a shared dispatcher has nothing to steal"
        );
    }
}

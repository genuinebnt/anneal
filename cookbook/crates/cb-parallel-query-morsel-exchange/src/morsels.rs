//! Morsel dispatch. `Morsels` is the whole scheduler: one atomic counter that hands out fixed-size row ranges.
//! `StealQueues` gives each worker its own lane first and lets it steal from the others when the lane runs dry.
//! `run_pipeline` runs one pipeline on every worker, each with thread-local state, and returns those states for the
//! merge.

use std::ops::Range;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering::Relaxed;
use std::thread;

/// Shared morsel dispatcher: ONE atomic counter is the whole scheduler. `take` is wait-free.
pub(crate) struct Morsels {
    next: AtomicUsize,
    total: usize,
    size: usize,
}
impl Morsels {
    pub(crate) fn new(total: usize, size: usize) -> Self {
        Morsels {
            next: AtomicUsize::new(0),
            total,
            size,
        }
    }
    pub(crate) fn take(&self) -> Option<Range<usize>> {
        let s = self.next.fetch_add(self.size, Relaxed);
        (s < self.total).then(|| s..(s + self.size).min(self.total))
    }
}

/// Per-worker lanes with stealing: each lane is a contiguous run of morsel indices claimed one at a time.
pub(crate) struct StealQueues {
    lanes: Vec<(AtomicUsize, usize)>, // (next morsel index, end index)
    total: usize,
    size: usize,
}
impl StealQueues {
    pub(crate) fn new(workers: usize, total: usize, size: usize) -> Self {
        let n_morsels = total.div_ceil(size);
        let per = n_morsels.div_ceil(workers);
        let lanes = (0..workers)
            .map(|w| {
                (
                    AtomicUsize::new((w * per).min(n_morsels)),
                    ((w + 1) * per).min(n_morsels),
                )
            })
            .collect();
        StealQueues { lanes, total, size }
    }
    /// Returns (rows, stolen?). Own lane first (cache/NUMA locality), then scan the other lanes round-robin.
    pub(crate) fn take(&self, me: usize) -> Option<(Range<usize>, bool)> {
        let n = self.lanes.len();
        for k in 0..n {
            let (next, end) = &self.lanes[(me + k) % n];
            let m = next.fetch_add(1, Relaxed);
            if m < *end {
                return Some((m * self.size..((m + 1) * self.size).min(self.total), k > 0));
            }
        }
        None
    }
}

/// Run one pipeline: every worker builds a thread-local state with `mk`, then repeatedly takes a morsel and calls `body`.
/// The per-worker states are returned for the (serial or parallel) merge phase.
pub(crate) fn run_pipeline<L: Send>(
    workers: usize,
    total: usize,
    morsel: usize,
    mk: impl Fn() -> L + Sync,
    body: impl Fn(&mut L, Range<usize>) + Sync,
) -> Vec<L> {
    let q = Morsels::new(total, morsel);
    thread::scope(|s| {
        let hs: Vec<_> = (0..workers)
            .map(|_| {
                s.spawn(|| {
                    let mut local = mk();
                    while let Some(r) = q.take() {
                        body(&mut local, r);
                    }
                    local
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn morsels_cover_every_row_once_and_the_last_one_is_short() {
        let q = Morsels::new(10, 4);
        let got: Vec<_> = std::iter::from_fn(|| q.take()).collect();
        assert_eq!(got, vec![0..4, 4..8, 8..10]);
        assert_eq!(q.take(), None, "an empty dispatcher stays empty");
    }

    #[test]
    fn a_worker_drains_its_own_lane_before_it_steals() {
        let q = StealQueues::new(2, 8, 2); // 4 morsels: lane 0 = {0, 1}, lane 1 = {2, 3}
        assert_eq!(q.take(1), Some((4..6, false)));
        assert_eq!(q.take(1), Some((6..8, false)));
        assert_eq!(
            q.take(1),
            Some((0..2, true)),
            "lane 1 is empty, so worker 1 steals"
        );
    }

    #[test]
    fn run_pipeline_returns_one_state_per_worker() {
        let states = run_pipeline(3, 1000, 7, || 0usize, |n, r| *n += r.len());
        assert_eq!(states.len(), 3);
        assert_eq!(states.iter().sum::<usize>(), 1000);
    }
}

//! The settings (flush size, graph parameters, planner thresholds, compaction triggers) and the atomic counters
//! that METRICS reports.

use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::Relaxed;

#[derive(Clone, Debug)]
pub struct Config {
    /// memtable rows that trigger a flush
    pub(crate) flush_at: usize,
    /// segments with at most this many rows get no graph
    pub(crate) flat_threshold: usize,
    /// filters matching at most this many rows of a graph segment are scanned exactly
    pub(crate) exact_scan_limit: usize,
    /// at or above this selectivity use POST filtering, below it IN filtering
    pub(crate) post_min_selectivity: f64,
    pub(crate) m: usize,
    pub(crate) ef_construction: usize,
    pub(crate) ef_search: usize,
    pub(crate) oversample: usize,
    /// more segments than this triggers a merge of the smallest ones
    pub(crate) max_segments: usize,
    /// a segment with a larger dead fraction is rewritten
    pub(crate) max_dead_ratio: f64,
    pub(crate) auto_compact: bool,
}
impl Default for Config {
    fn default() -> Config {
        Config {
            flush_at: 500,
            flat_threshold: 128,
            exact_scan_limit: 100,
            post_min_selectivity: 0.6,
            m: 12,
            ef_construction: 80,
            ef_search: 64,
            oversample: 4,
            max_segments: 4,
            max_dead_ratio: 0.3,
            auto_compact: true,
        }
    }
}

// ============================================================ metrics ============================================================
#[derive(Default)]
pub(crate) struct Metrics {
    pub(crate) writes: AtomicU64,
    pub(crate) deletes: AtomicU64,
    pub(crate) queries: AtomicU64,
    pub(crate) flushes: AtomicU64,
    pub(crate) compactions: AtomicU64,
    pub(crate) stale_compactions: AtomicU64,
    pub(crate) checkpoints: AtomicU64,
    pub(crate) wal_bytes: AtomicU64,
    pub(crate) wal_replayed: AtomicU64,
    pub(crate) plan_flat: AtomicU64,
    pub(crate) plan_pre: AtomicU64,
    pub(crate) plan_post: AtomicU64,
    pub(crate) plan_in: AtomicU64,
    pub(crate) plan_fallback: AtomicU64,
    pub(crate) distance_calls: AtomicU64,
}
impl Metrics {
    pub(crate) fn rows(&self) -> Vec<(&'static str, u64)> {
        macro_rules! rows {
            ($($f:ident),*) => { vec![$((stringify!($f), self.$f.load(Relaxed))),*] };
        }
        rows!(
            writes,
            deletes,
            queries,
            flushes,
            compactions,
            stale_compactions,
            checkpoints,
            wal_bytes,
            wal_replayed,
            plan_flat,
            plan_pre,
            plan_post,
            plan_in,
            plan_fallback,
            distance_calls
        )
    }
}
pub(crate) fn bump(c: &AtomicU64, by: u64) {
    c.fetch_add(by, Relaxed);
}

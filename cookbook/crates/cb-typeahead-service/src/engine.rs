//! The engine: an index behind a store (an RwLock, or copy-and-swap Arc snapshots), a cache stamped with the
//! generation its entries are valid for, serialised writers, and the counters `/metrics` reports.

use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, Mutex, RwLock};

use crate::K;
use crate::clock::{Clock, Histogram};
use crate::index::{Applied, Hit, Index, oracle};
use crate::lru::{CKey, Lru};
use crate::terms::{Op, Terms};
use crate::text::{Kind, class_of, normalize};

/// How the index is shared between readers and the writer.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum StoreKind {
    RwLock,
    Snapshot,
}

pub(crate) enum Store {
    Rw(RwLock<Index>),
    Cow(RwLock<Arc<Index>>),
}

impl Store {
    pub(crate) fn new(kind: StoreKind) -> Store {
        match kind {
            StoreKind::RwLock => Store::Rw(RwLock::new(Index::new())),
            StoreKind::Snapshot => Store::Cow(RwLock::new(Arc::new(Index::new()))),
        }
    }
    /// Run a read-only closure on a consistent index. RwLock: holds the read lock for the whole query.
    /// Snapshot: holds the lock only to clone the Arc, then queries lock-free.
    pub(crate) fn with<R>(&self, f: impl FnOnce(&Index) -> R) -> R {
        match self {
            Store::Rw(l) => f(&l.read().unwrap()),
            Store::Cow(l) => {
                let snap = l.read().unwrap().clone();
                f(&snap)
            }
        }
    }
    /// Callers serialise writers (Engine::writer). Snapshot: clone the whole index, mutate the copy, swap the pointer.
    fn update<R>(&self, f: impl FnOnce(&mut Index) -> R) -> R {
        match self {
            Store::Rw(l) => f(&mut l.write().unwrap()),
            Store::Cow(l) => {
                let mut next = (**l.read().unwrap()).clone();
                let r = f(&mut next);
                *l.write().unwrap() = Arc::new(next);
                r
            }
        }
    }
}

struct Cache {
    lru: Lru,
    epoch: u64, // generation all entries are valid for
}

pub(crate) struct Stats {
    suggests: AtomicU64,
    pub(crate) hits: AtomicU64,
    pub(crate) misses: AtomicU64,
    events: AtomicU64,
    unknown_events: AtomicU64,
    adds: AtomicU64,
    pub(crate) invalidated: AtomicU64,
    pub(crate) latency: Histogram,
}

/// The whole search: index, store, cache, writer lock and counters. Share it as an `Arc<Engine>`.
pub struct Engine {
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) store: Store,
    writer: Mutex<()>,
    cache: Mutex<Cache>,
    pub(crate) stats: Stats,
}

/// The answer to one query, with the generation it was computed from and whether the cache had it.
pub struct Answer {
    pub epoch: u64,
    pub cached: bool,
    pub norm: String,
    pub hits: Arc<Vec<Hit>>,
}

impl Engine {
    /// An engine on the given store, with a cache of `cache_cap` answers (0 turns it off), loaded with `seed`.
    pub fn new(
        kind: StoreKind,
        clock: Arc<dyn Clock>,
        cache_cap: usize,
        seed: Vec<(String, u32)>,
    ) -> Engine {
        let e = Engine {
            clock,
            store: Store::new(kind),
            writer: Mutex::new(()),
            cache: Mutex::new(Cache {
                lru: Lru::new(cache_cap),
                epoch: 0,
            }),
            stats: Stats {
                suggests: AtomicU64::new(0),
                hits: AtomicU64::new(0),
                misses: AtomicU64::new(0),
                events: AtomicU64::new(0),
                unknown_events: AtomicU64::new(0),
                adds: AtomicU64::new(0),
                invalidated: AtomicU64::new(0),
                latency: Histogram::new(),
            },
        };
        e.apply(Op::Add(seed));
        e
    }

    /// Up to `limit` suggestions for `q` (the limit is clamped to 1..=K).
    pub fn suggest(&self, q: &str, limit: usize) -> Answer {
        let norm = normalize(q);
        let limit = limit.clamp(1, K);
        self.stats.suggests.fetch_add(1, SeqCst);
        let key = (norm.clone(), limit);
        let (epoch, hits, cached) = self.store.with(|idx| {
            let epoch = idx.epoch;
            {
                let mut c = self.cache.lock().unwrap();
                if c.epoch == epoch
                    && let Some(h) = c.lru.get(&key)
                {
                    return (epoch, h, true);
                }
            }
            let hits = Arc::new(idx.search(&norm, limit));
            self.remember(key.clone(), hits.clone(), epoch);
            (epoch, hits, false)
        });
        (if cached {
            &self.stats.hits
        } else {
            &self.stats.misses
        })
        .fetch_add(1, SeqCst);
        Answer {
            epoch,
            cached,
            norm,
            hits,
        }
    }

    /// Stores an answer computed from generation `epoch`, but never one computed from an older generation: with
    /// snapshots, a writer may have changed the index and cleaned the cache while the search was running.
    pub(crate) fn remember(&self, key: CKey, hits: Arc<Vec<Hit>>, epoch: u64) {
        let mut c = self.cache.lock().unwrap();
        if c.epoch == epoch {
            c.lru.put(key, hits);
        }
    }

    /// Writers are serialised. After the index changes, drop exactly the cache entries the change can affect and
    /// move the cache to the new generation in one critical section.
    pub fn apply(&self, op: Op) -> Applied {
        let _w = self.writer.lock().unwrap();
        let now = self.clock.now();
        let (epoch, applied) = self.store.update(|idx| {
            let a = idx.apply(&op, now);
            (idx.epoch, a)
        });
        match &op {
            Op::Event(_) if applied.changed => self.stats.events.fetch_add(1, SeqCst),
            Op::Event(_) => self.stats.unknown_events.fetch_add(1, SeqCst),
            Op::Add(_) => self.stats.adds.fetch_add(applied.added as u64, SeqCst),
        };
        if applied.changed {
            let mut c = self.cache.lock().unwrap();
            let dropped = c
                .lru
                .retain(|(q, _)| !applied.norms.iter().any(|t| class_of(q, t).is_some()));
            self.stats.invalidated.fetch_add(dropped as u64, SeqCst);
            c.epoch = epoch;
        }
        applied
    }

    pub(crate) fn oracle_now(&self, q: &str, limit: usize) -> Vec<(u32, Kind, u8)> {
        self.store
            .with(|idx| oracle(&idx.terms, q, limit.clamp(1, K)))
    }
    /// The index generation: it moves on with every change.
    pub fn epoch(&self) -> u64 {
        self.store.with(|i| i.epoch)
    }
    /// How many distinct (normalized) terms are indexed.
    pub fn term_count(&self) -> usize {
        self.store.with(|i| i.terms.list.len())
    }
    pub(crate) fn terms_clone(&self) -> Terms {
        self.store.with(|i| i.terms.clone())
    }

    /// The counters and latency quantiles, in the Prometheus text format.
    pub fn metrics_text(&self) -> String {
        let s = &self.stats;
        let mut o = String::new();
        let mut line = |name: &str, kind: &str, v: String| {
            o.push_str(&format!("# TYPE {name} {kind}\n{name} {v}\n"))
        };
        line(
            "typeahead_suggest_requests_total",
            "counter",
            s.suggests.load(SeqCst).to_string(),
        );
        line(
            "typeahead_cache_hits_total",
            "counter",
            s.hits.load(SeqCst).to_string(),
        );
        line(
            "typeahead_cache_misses_total",
            "counter",
            s.misses.load(SeqCst).to_string(),
        );
        line(
            "typeahead_cache_invalidated_total",
            "counter",
            s.invalidated.load(SeqCst).to_string(),
        );
        line(
            "typeahead_events_total",
            "counter",
            s.events.load(SeqCst).to_string(),
        );
        line(
            "typeahead_terms_added_total",
            "counter",
            s.adds.load(SeqCst).to_string(),
        );
        line(
            "typeahead_indexed_terms",
            "gauge",
            self.term_count().to_string(),
        );
        line(
            "typeahead_index_generation",
            "gauge",
            self.epoch().to_string(),
        );
        o.push_str("# TYPE typeahead_suggest_latency_us summary\n");
        for q in [0.5, 0.9, 0.99] {
            o.push_str(&format!(
                "typeahead_suggest_latency_us{{quantile=\"{q}\"}} {}\n",
                s.latency.quantile(q)
            ));
        }
        o.push_str(&format!(
            "typeahead_suggest_latency_us_sum {}\ntypeahead_suggest_latency_us_count {}\n",
            s.latency.sum.load(SeqCst),
            s.latency.count.load(SeqCst)
        ));
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::ManualClock;

    fn engine(kind: StoreKind) -> Engine {
        let seed = ["rust", "ruby", "python", "pytorch"]
            .map(|t| (t.to_string(), 1))
            .to_vec();
        Engine::new(kind, Arc::new(ManualClock::new(0)), 16, seed)
    }

    #[test]
    fn a_write_drops_only_the_cache_entries_it_can_change() {
        let e = engine(StoreKind::RwLock);
        e.suggest("ru", 5);
        e.suggest("py", 5);
        e.apply(Op::Event("ruby".into()));
        assert!(!e.suggest("ru", 5).cached, "ruby matches 'ru': dropped");
        assert!(e.suggest("py", 5).cached, "ruby cannot match 'py': kept");
        assert_eq!(e.stats.invalidated.load(SeqCst), 1);
    }

    #[test]
    fn both_stores_answer_the_same() {
        let (a, b) = (engine(StoreKind::RwLock), engine(StoreKind::Snapshot));
        for e in [&a, &b] {
            e.apply(Op::Event("pytorch".into()));
            e.apply(Op::Add(vec![("rustup".into(), 3)]));
        }
        for q in ["r", "ru", "py", "pyton", "rsut"] {
            let terms = |e: &Engine| {
                e.suggest(q, 5)
                    .hits
                    .iter()
                    .map(|h| h.term.clone())
                    .collect::<Vec<_>>()
            };
            assert_eq!(terms(&a), terms(&b), "{q}");
        }
        assert_eq!(a.epoch(), b.epoch());
    }
}

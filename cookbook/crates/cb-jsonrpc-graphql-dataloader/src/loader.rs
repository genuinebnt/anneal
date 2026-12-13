//! The DataLoader. A resolver asks for ONE key. The first caller becomes the dispatcher: it yields to the scheduler
//! until a whole round passes with no new key (every sibling resolver has asked), then makes ONE batched call for
//! all of them and caches the answers. It must live for one request only: a global cache would leak data between
//! users and go stale.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering::SeqCst;
struct LState<V> {
    cache: HashMap<u64, V>,
    pending: Vec<u64>,
    dispatching: bool,
}
/// The batched lookup: all the keys of one round in, one value per key out.
type BatchFn<V> = Box<dyn Fn(&[u64]) -> HashMap<u64, V> + Send + Sync>;

pub(crate) struct Loader<V: Clone> {
    f: BatchFn<V>,
    st: Mutex<LState<V>>,
    pub(crate) batches: AtomicU32,
    cache_hits: AtomicU32,
}
impl<V: Clone> Loader<V> {
    pub(crate) fn new(f: impl Fn(&[u64]) -> HashMap<u64, V> + Send + Sync + 'static) -> Self {
        Loader {
            f: Box::new(f),
            st: Mutex::new(LState {
                cache: HashMap::new(),
                pending: vec![],
                dispatching: false,
            }),
            batches: AtomicU32::new(0),
            cache_hits: AtomicU32::new(0),
        }
    }
    /// Callers just ask for ONE key. Keys requested by sibling resolvers are gathered and fetched together.
    pub(crate) async fn load(&self, k: u64) -> V {
        let mut registered = false;
        loop {
            let become_dispatcher = {
                let mut s = self.st.lock().unwrap();
                if let Some(v) = s.cache.get(&k) {
                    if !registered {
                        self.cache_hits.fetch_add(1, SeqCst);
                    }
                    return v.clone();
                }
                if !registered {
                    if !s.pending.contains(&k) {
                        s.pending.push(k);
                    }
                    registered = true;
                }
                if s.dispatching {
                    false
                } else {
                    s.dispatching = true;
                    true
                }
            };
            if become_dispatcher {
                // wait until a whole scheduling round passes without new keys: every sibling has had its say
                let mut seen = usize::MAX;
                loop {
                    tokio::task::yield_now().await;
                    let n = self.st.lock().unwrap().pending.len();
                    if n == seen {
                        break;
                    }
                    seen = n;
                }
                let batch = std::mem::take(&mut self.st.lock().unwrap().pending);
                let res = (self.f)(&batch); // ONE backend call for the whole batch
                self.batches.fetch_add(1, SeqCst);
                let mut s = self.st.lock().unwrap();
                s.cache.extend(res);
                s.dispatching = false;
            } else {
                tokio::task::yield_now().await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// Every batch the loader asked for, in order.
    type Calls = Arc<Mutex<Vec<Vec<u64>>>>;

    fn doubling() -> (Loader<u64>, Calls) {
        let seen = Arc::new(Mutex::new(vec![]));
        let log = seen.clone();
        let loader = Loader::new(move |ids: &[u64]| {
            log.lock().unwrap().push(ids.to_vec());
            ids.iter().map(|&k| (k, k * 2)).collect()
        });
        (loader, seen)
    }

    #[tokio::test]
    async fn keys_asked_for_together_are_fetched_in_one_call() {
        let (loader, seen) = doubling();
        let got = futures_util::future::join_all([3, 1, 3, 2].map(|k| loader.load(k))).await;
        assert_eq!(got, [6, 2, 6, 4]);
        assert_eq!(
            *seen.lock().unwrap(),
            [vec![3, 1, 2]],
            "one call, each key once"
        );
        assert_eq!(loader.batches.load(SeqCst), 1);
    }

    #[tokio::test]
    async fn a_cached_key_costs_no_call() {
        let (loader, seen) = doubling();
        assert_eq!(loader.load(5).await, 10);
        assert_eq!(loader.load(5).await, 10);
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert_eq!(loader.cache_hits.load(SeqCst), 1);
    }
}

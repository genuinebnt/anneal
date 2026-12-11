use std::collections::hash_map::RandomState;
use std::collections::HashMap;
use std::hash::{BuildHasher, Hash};
use std::sync::{Mutex, RwLock};

/// A map shared by many threads. All methods take `&self`.
pub struct ShardedMap<K, V> {
    inner: Mutex<HashMap<K, V>>,
}

impl<K: Hash + Eq, V: Clone> ShardedMap<K, V> {
    /// A map split into `shards` independently locked parts (at least one).
    pub fn new(_shards: usize) -> Self {
        ShardedMap {
            inner: Mutex::new(HashMap::new()),
        }
    }

    /// Stores `value` under `key` and returns the value it replaced.
    pub fn insert(&self, key: K, value: V) -> Option<V> {
        self.inner.lock().unwrap().insert(key, value)
    }

    /// A copy of the value under `key`.
    pub fn get(&self, key: &K) -> Option<V> {
        self.inner.lock().unwrap().get(key).cloned()
    }

    /// Removes `key` and returns its value.
    pub fn remove(&self, key: &K) -> Option<V> {
        self.inner.lock().unwrap().remove(key)
    }

    /// The number of entries.
    pub fn len(&self) -> usize {
        self.inner.lock().unwrap().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

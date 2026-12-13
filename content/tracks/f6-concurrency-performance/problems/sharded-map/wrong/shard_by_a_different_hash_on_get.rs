use std::collections::hash_map::RandomState;
use std::collections::HashMap;
use std::hash::{BuildHasher, Hash};
use std::sync::RwLock;

/// A map shared by many threads. All methods take `&self`.
pub struct ShardedMap<K, V> {
    hasher: RandomState,
    shards: Vec<RwLock<HashMap<K, V>>>,
}

impl<K: Hash + Eq, V: Clone> ShardedMap<K, V> {
    /// A map split into `shards` independently locked parts (at least one).
    pub fn new(shards: usize) -> Self {
        let n = shards.max(1);
        ShardedMap {
            hasher: RandomState::new(),
            shards: (0..n).map(|_| RwLock::new(HashMap::new())).collect(),
        }
    }

    fn shard(&self, key: &K) -> &RwLock<HashMap<K, V>> {
        &self.shards[self.hasher.hash_one(key) as usize % self.shards.len()]
    }

    /// Stores `value` under `key` and returns the value it replaced.
    pub fn insert(&self, key: K, value: V) -> Option<V> {
        self.shard(&key).write().unwrap().insert(key, value)
    }

    /// A copy of the value under `key`.
    pub fn get(&self, key: &K) -> Option<V> {
        self.shards[(self.hasher.hash_one(key) as usize + 1) % self.shards.len()]
            .read()
            .unwrap()
            .get(key)
            .cloned()
    }

    /// Removes `key` and returns its value.
    pub fn remove(&self, key: &K) -> Option<V> {
        self.shard(key).write().unwrap().remove(key)
    }

    /// The number of entries.
    pub fn len(&self) -> usize {
        self.shards.iter().map(|s| s.read().unwrap().len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

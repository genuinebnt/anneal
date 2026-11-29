//! One sorted run (an SSTable): immutable entries sorted by key, its key range and seq range, and its bloom filter.

use crate::bloom::Bloom;

#[derive(Clone, Copy, Debug)]
/// One version of a key: a value, or a tombstone. `seq` orders the versions of one key.
pub(crate) struct Entry {
    pub(crate) key: u64,
    pub(crate) seq: u64,
    pub(crate) val: Option<u64>, // None = tombstone
}

#[derive(Clone)]
/// An immutable sorted run. `min`/`max` and `min_seq`/`max_seq` let a read skip it without opening it.
pub(crate) struct Sst {
    pub(crate) entries: Vec<Entry>,
    pub(crate) min: u64,
    pub(crate) max: u64,
    pub(crate) min_seq: u64,
    pub(crate) max_seq: u64,
    pub(crate) bloom: Option<Bloom>,
}
impl Sst {
    pub(crate) fn find(&self, key: u64) -> Option<Entry> {
        self.entries
            .binary_search_by_key(&key, |e| e.key)
            .ok()
            .map(|i| self.entries[i])
    }
    pub(crate) fn covers(&self, key: u64) -> bool {
        self.min <= key && key <= self.max
    }
    pub(crate) fn keys(&self) -> Vec<u64> {
        self.entries.iter().map(|e| e.key).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(keys: &[u64]) -> Sst {
        let entries: Vec<Entry> = keys
            .iter()
            .enumerate()
            .map(|(i, &key)| Entry {
                key,
                seq: i as u64 + 1,
                val: Some(key * 10),
            })
            .collect();
        Sst {
            min: keys[0],
            max: *keys.last().unwrap(),
            min_seq: 1,
            max_seq: keys.len() as u64,
            entries,
            bloom: None,
        }
    }

    #[test]
    fn find_is_a_binary_search_over_the_sorted_entries() {
        let s = run(&[2, 4, 8, 16]);
        assert_eq!(s.find(8).map(|e| e.val), Some(Some(80)));
        assert!(s.find(5).is_none(), "a key between two entries is absent");
        assert_eq!(s.keys(), vec![2, 4, 8, 16]);
    }

    #[test]
    fn covers_is_the_key_range_check_that_skips_a_run() {
        let s = run(&[10, 20, 30]);
        assert!(s.covers(10) && s.covers(25) && s.covers(30));
        assert!(!s.covers(9) && !s.covers(31));
    }
}

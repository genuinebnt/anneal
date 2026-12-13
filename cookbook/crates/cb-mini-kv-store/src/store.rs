//! The store: the memtable, the log and the tables together. Writes are logged before they are applied; a full
//! memtable is flushed into a table; reads go newest to oldest; compaction merges every table into one.

use std::collections::BTreeMap;
use std::fs;
use std::ops::Bound;
use std::path::{Path, PathBuf};

use crate::error::{KvError, Result};
use crate::merge::merge_sources;
use crate::record::{Entry, Key, Val};
use crate::sstable::{DirSync, SsTable, sync_dir};
use crate::wal::Wal;

// ---------- the store ----------
#[derive(Default, Debug)]
pub(crate) struct Stats {
    pub(crate) bloom_skips: u64,
    pub(crate) table_reads: u64,
    pub(crate) failed_auto_flushes: u64,
}

pub struct Store {
    dir: PathBuf,
    memtable: BTreeMap<Key, Val>,
    mem_bytes: usize,
    pub(crate) wal: Wal,
    pub(crate) tables: Vec<SsTable>, // oldest first
    next_id: u64,
    flush_threshold: usize,
    pub(crate) stats: Stats,
    pub(crate) dir_sync: DirSync,
}

impl Store {
    /// Open == recover: delete leftover temp files, load tables, replay the WAL into a fresh memtable.
    pub fn open(dir: &Path, flush_threshold: usize) -> Result<Store> {
        fs::create_dir_all(dir)?;
        let mut found = Vec::new();
        for ent in fs::read_dir(dir)? {
            let path = ent?.path();
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            if name.ends_with(".tmp") {
                fs::remove_file(&path)?; // crash during a flush or compaction: the table never became visible
            } else if let Some(id) = name
                .strip_prefix("sst_")
                .and_then(|n| n.strip_suffix(".sst"))
            {
                found.push((
                    id.parse::<u64>()
                        .map_err(|_| KvError::Corrupt("bad table name"))?,
                    path,
                ));
            }
        }
        found.sort();
        let tables = found
            .iter()
            .map(|(id, p)| SsTable::open(p, *id))
            .collect::<Result<Vec<_>>>()?;
        let next_id = tables.last().map_or(1, |t| t.id + 1);
        let (wal, entries) = Wal::open(&dir.join("wal.log"))?;
        let mut store = Store {
            dir: dir.to_path_buf(),
            memtable: BTreeMap::new(),
            mem_bytes: 0,
            wal,
            tables,
            next_id,
            flush_threshold,
            stats: Stats::default(),
            dir_sync: sync_dir,
        };
        for (k, v) in entries {
            store.mem_insert(k, v);
        }
        Ok(store)
    }

    fn mem_insert(&mut self, key: Key, val: Val) {
        self.mem_bytes += key.len() + val.as_ref().map_or(0, Vec::len) + 16;
        self.memtable.insert(key, val);
    }

    /// log first, memtable second: if we crash in between, replay redoes the write; the reverse order could lose acknowledged data
    fn apply(&mut self, key: &[u8], val: Option<&[u8]>) -> Result<()> {
        self.wal.append(key, val)?;
        self.mem_insert(key.to_vec(), val.map(<[u8]>::to_vec));
        // the write has happened whatever becomes of the flush: an Err here would tell the caller it had not.
        // The memtable and log keep everything, and the next write tries again.
        if self.mem_bytes >= self.flush_threshold && self.flush().is_err() {
            self.stats.failed_auto_flushes += 1;
        }
        Ok(())
    }
    pub fn put(&mut self, key: &[u8], val: &[u8]) -> Result<()> {
        self.apply(key, Some(val))
    }
    pub fn delete(&mut self, key: &[u8]) -> Result<()> {
        self.apply(key, None)
    }
    pub fn wal_len(&self) -> u64 {
        self.wal.len
    }

    pub fn get(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>> {
        if let Some(v) = self.memtable.get(key) {
            return Ok(v.clone());
        }
        for t in self.tables.iter().rev() {
            if !t.bloom.may_contain(key) {
                self.stats.bloom_skips += 1;
                continue;
            }
            self.stats.table_reads += 1;
            if let Some(v) = t.get(key)? {
                return Ok(v); // first hit wins, even a tombstone
            }
        }
        Ok(None)
    }

    /// keys in [from, to): overlay oldest tables first, memtable last, so newer versions overwrite older ones
    pub fn scan(&self, from: &[u8], to: &[u8]) -> Result<Vec<(Key, Vec<u8>)>> {
        if from >= to {
            return Ok(Vec::new()); // BTreeMap::range panics when start > end
        }
        let mut merged: BTreeMap<Key, Val> = BTreeMap::new();
        for t in &self.tables {
            for (k, v) in t.read_all()? {
                if k.as_slice() >= from && k.as_slice() < to {
                    merged.insert(k, v);
                }
            }
        }
        for (k, v) in self
            .memtable
            .range::<[u8], _>((Bound::Included(from), Bound::Excluded(to)))
        {
            merged.insert(k.clone(), v.clone());
        }
        Ok(merged
            .into_iter()
            .filter_map(|(k, v)| v.map(|v| (k, v)))
            .collect())
    }

    /// table first, WAL reset second: a crash in between replays records that are already in the table, which is harmless
    pub fn flush(&mut self) -> Result<()> {
        if self.memtable.is_empty() {
            return Ok(());
        }
        let entries: Vec<Entry> = self
            .memtable
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let table = SsTable::write(&self.dir, self.next_id, &entries, self.dir_sync)?;
        self.tables.push(table);
        self.next_id += 1;
        self.memtable.clear();
        self.mem_bytes = 0;
        self.wal.reset()
    }

    /// full compaction: merge every table into one, then delete the old files OLDEST FIRST. The order matters: the merged table holds
    /// no tombstones, so the table with a delete marker must outlive every older table that still holds the deleted value. Then any
    /// state a crash or a failed delete leaves behind reads the same as before.
    pub fn compact(&mut self) -> Result<()> {
        self.compact_with(|path| fs::remove_file(path))
    }

    /// `compact` with the delete passed in, so that a check can make it fail
    pub(crate) fn compact_with(
        &mut self,
        mut remove: impl FnMut(&Path) -> std::io::Result<()>,
    ) -> Result<()> {
        if self.tables.len() < 2 {
            return Ok(());
        }
        let sources = self
            .tables
            .iter()
            .rev()
            .map(SsTable::read_all)
            .collect::<Result<Vec<_>>>()?;
        let merged = merge_sources(sources, true);
        let new_table = if merged.is_empty() {
            None
        } else {
            Some(SsTable::write(
                &self.dir,
                self.next_id,
                &merged,
                self.dir_sync,
            )?)
        };
        self.next_id += 1;
        let old = self.tables.len();
        self.tables.extend(new_table); // newest: it is visible on disk already
        for _ in 0..old {
            // forget a table only after its file is gone; on an error the list still matches the directory.
            // (Draining the list here lost EVERY table when one delete failed: dropping a Drain removes the rest.)
            remove(&self.tables[0].path)?;
            self.tables.remove(0);
            // make this removal durable before the next one: after a power cut, "oldest first" must still hold
            (self.dir_sync)(&self.dir)?;
        }
        Ok(())
    }

    pub(crate) fn sst_files_on_disk(&self) -> Result<usize> {
        let names = fs::read_dir(&self.dir)?
            .map(|e| e.map(|e| e.file_name()))
            .collect::<std::io::Result<Vec<_>>>()?;
        Ok(names
            .iter()
            .filter(|n| n.to_string_lossy().ends_with(".sst"))
            .count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::TempDir;

    #[test]
    fn reads_see_the_newest_write_wherever_it_lives() {
        let tmp = TempDir::new("kv_unit_store_layers").unwrap();
        let mut s = Store::open(tmp.path(), 1 << 20).unwrap();
        s.put(b"a", b"table").unwrap();
        s.put(b"b", b"table").unwrap();
        s.flush().unwrap();
        s.put(b"a", b"memtable").unwrap();
        s.delete(b"b").unwrap();
        assert_eq!(s.get(b"a").unwrap(), Some(b"memtable".to_vec()));
        assert_eq!(
            s.get(b"b").unwrap(),
            None,
            "the tombstone hides the table's value"
        );
        assert_eq!(
            s.scan(b"a", b"c").unwrap(),
            [(b"a".to_vec(), b"memtable".to_vec())]
        );
    }

    #[test]
    fn a_flush_empties_the_log_and_a_full_memtable_flushes_itself() {
        let tmp = TempDir::new("kv_unit_store_flush").unwrap();
        let mut s = Store::open(tmp.path(), 64).unwrap();
        s.put(b"k", b"v").unwrap();
        assert!(s.wal_len() > 0 && s.tables.is_empty());
        s.put(b"long", &[0; 64]).unwrap();
        assert_eq!(
            (s.wal_len(), s.tables.len()),
            (0, 1),
            "past the threshold: flushed"
        );
    }

    #[test]
    fn compaction_leaves_one_table_and_drops_deleted_keys() {
        let tmp = TempDir::new("kv_unit_store_compact").unwrap();
        let mut s = Store::open(tmp.path(), 1 << 20).unwrap();
        for (k, v) in [(b"a", b"1"), (b"b", b"2"), (b"a", b"3")] {
            s.put(k, v).unwrap();
            s.flush().unwrap();
        }
        s.delete(b"b").unwrap();
        s.flush().unwrap();
        s.compact().unwrap();
        assert_eq!(s.tables.len(), 1);
        assert_eq!(s.sst_files_on_disk().unwrap(), 1);
        assert_eq!(
            s.tables[0].read_all().unwrap(),
            [(b"a".to_vec(), Some(b"3".to_vec()))]
        );
    }

    #[test]
    fn reopening_removes_leftover_temporary_files() {
        let tmp = TempDir::new("kv_unit_store_tmp").unwrap();
        fs::write(tmp.path().join("sst_000009.tmp"), b"half a table").unwrap();
        let s = Store::open(tmp.path(), 1 << 20).unwrap();
        assert!(!tmp.path().join("sst_000009.tmp").exists());
        assert_eq!(s.next_id, 1);
    }
}

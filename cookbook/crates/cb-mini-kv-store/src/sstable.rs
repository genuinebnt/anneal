//! The SSTable: an immutable sorted file of records with a sparse index, a bloom filter and a checksummed footer.
//! It is written to a temporary name, synced, renamed into place, and then the directory is synced.

use std::cmp::Ordering;
use std::fs;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::bloom::Bloom;
use crate::error::{KvError, Result};
use crate::record::{Entry, Key, Val, crc32, decode_entry, encode_entry, take, take_u32, take_u64};

// ---------- directory sync ----------
/// how the store makes a change of names (rename, remove) durable. A function pointer, so that a check can watch or fail it.
pub(crate) type DirSync = fn(&Path) -> std::io::Result<()>;

/// syncing a file does not make its NAME durable: that needs a sync of the directory (opening one read-only works on Unix)
pub(crate) fn sync_dir(dir: &Path) -> std::io::Result<()> {
    File::open(dir)?.sync_all()
}

// ---------- SSTable: [data][index][bloom][footer: data_end, bloom_off, count, crc32, magic] ----------
const INDEX_EVERY: usize = 16;
const MAGIC: u32 = 0x5353_5431;
const FOOTER: usize = 32;

pub(crate) struct SsTable {
    pub(crate) id: u64,
    pub(crate) path: PathBuf,
    index: Vec<(Key, u64)>, // sparse: first key of every 16th record -> file offset
    pub(crate) data_end: u64,
    pub(crate) bloom: Bloom,
}

impl SsTable {
    pub(crate) fn path_for(dir: &Path, id: u64) -> PathBuf {
        dir.join(format!("sst_{id:06}.sst"))
    }

    /// write to a temp file, fsync, rename, fsync the directory: readers/recovery never see a half-written table under its final
    /// name, and when this returns the name is durable too, so the caller may discard what the table replaces
    pub(crate) fn write(dir: &Path, id: u64, entries: &[Entry], sync: DirSync) -> Result<SsTable> {
        let (mut buf, mut index) = (Vec::new(), Vec::new());
        for (i, (k, v)) in entries.iter().enumerate() {
            if i % INDEX_EVERY == 0 {
                index.push((k.clone(), buf.len() as u64));
            }
            encode_entry(k, v.as_deref(), &mut buf);
        }
        let data_end = buf.len() as u64;
        buf.extend((index.len() as u32).to_le_bytes());
        for (k, off) in &index {
            buf.extend((k.len() as u32).to_le_bytes());
            buf.extend_from_slice(k);
            buf.extend(off.to_le_bytes());
        }
        let bloom_off = buf.len() as u64;
        let bloom = Bloom::build(entries);
        bloom.encode(&mut buf);
        for n in [data_end, bloom_off, entries.len() as u64] {
            buf.extend(n.to_le_bytes());
        }
        let crc = crc32(&buf);
        buf.extend(crc.to_le_bytes());
        buf.extend(MAGIC.to_le_bytes());

        let path = Self::path_for(dir, id);
        let tmp = path.with_extension("tmp");
        let mut f = File::create(&tmp)?;
        f.write_all(&buf)?;
        f.sync_all()?;
        fs::rename(&tmp, &path)?;
        sync(dir)?;
        Ok(SsTable {
            id,
            path,
            index,
            data_end,
            bloom,
        })
    }

    /// load index + bloom into memory; data stays on disk. The whole-file checksum is verified once, here.
    pub(crate) fn open(path: &Path, id: u64) -> Result<SsTable> {
        let bytes = fs::read(path)?;
        let body_len = bytes
            .len()
            .checked_sub(FOOTER)
            .ok_or(KvError::Corrupt("file too short"))?;
        let mut pos = body_len;
        let (data_end, bloom_off) = (take_u64(&bytes, &mut pos)?, take_u64(&bytes, &mut pos)?);
        let _count = take_u64(&bytes, &mut pos)?;
        let (crc, magic) = (take_u32(&bytes, &mut pos)?, take_u32(&bytes, &mut pos)?);
        if magic != MAGIC || crc != crc32(&bytes[..body_len + 24]) {
            return Err(KvError::Corrupt("bad sstable footer or checksum"));
        }
        let (data_end_u, bloom_off_u) = (data_end as usize, bloom_off as usize);
        if data_end_u > bloom_off_u || bloom_off_u > body_len {
            return Err(KvError::Corrupt("bad sstable offsets"));
        }
        let section = &bytes[data_end_u..bloom_off_u];
        let mut pos = 0;
        let n = take_u32(section, &mut pos)?;
        let mut index: Vec<(Key, u64)> = Vec::new();
        for _ in 0..n {
            let klen = take_u32(section, &mut pos)? as usize;
            let key = take(section, &mut pos, klen)?.to_vec();
            let off = take_u64(section, &mut pos)?;
            // a valid checksum does not make offsets sensible: reads compute `end - start` and allocate that much
            let in_order = match index.last() {
                None => off == 0,
                Some((last_key, last)) => *last_key < key && *last < off,
            };
            if !in_order || off >= data_end {
                return Err(KvError::Corrupt("bad sstable index"));
            }
            index.push((key, off));
        }
        if pos != section.len() || index.is_empty() != (data_end == 0) {
            return Err(KvError::Corrupt("bad sstable index"));
        }
        let bloom = Bloom::decode(&bytes[bloom_off_u..body_len])?;
        Ok(SsTable {
            id,
            path: path.to_path_buf(),
            index,
            data_end,
            bloom,
        })
    }

    fn read_range(&self, start: u64, end: u64) -> Result<Vec<u8>> {
        let mut f = File::open(&self.path)?;
        f.seek(SeekFrom::Start(start))?;
        let mut buf = vec![0u8; (end - start) as usize];
        f.read_exact(&mut buf)?;
        Ok(buf)
    }

    /// Some(None) = a tombstone lives here (stop searching older tables); None = key not in this table.
    pub(crate) fn get(&self, key: &[u8]) -> Result<Option<Val>> {
        let slot = self.index.partition_point(|(k, _)| k.as_slice() <= key);
        if slot == 0 {
            return Ok(None); // smaller than the table's first key
        }
        let start = self.index[slot - 1].1;
        let end = self.index.get(slot).map_or(self.data_end, |e| e.1);
        let buf = self.read_range(start, end)?; // at most INDEX_EVERY records
        let mut pos = 0;
        while pos < buf.len() {
            let (k, v) = decode_entry(&buf, &mut pos)?;
            match k.as_slice().cmp(key) {
                Ordering::Equal => return Ok(Some(v)),
                Ordering::Greater => break, // sorted: we passed where it would be
                Ordering::Less => {}
            }
        }
        Ok(None)
    }

    pub(crate) fn read_all(&self) -> Result<Vec<Entry>> {
        let buf = self.read_range(0, self.data_end)?;
        let (mut out, mut pos) = (Vec::new(), 0);
        while pos < buf.len() {
            out.push(decode_entry(&buf, &mut pos)?);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::TempDir;

    fn entries() -> Vec<Entry> {
        (0..50)
            .map(|i| {
                (
                    format!("k{:03}", i * 2).into_bytes(),
                    (i % 7 != 0).then(|| vec![i as u8]),
                )
            })
            .collect()
    }

    #[test]
    fn every_key_is_found_through_the_sparse_index() {
        let tmp = TempDir::new("kv_unit_sst_get").unwrap();
        let table = SsTable::write(tmp.path(), 1, &entries(), sync_dir).unwrap();
        assert_eq!(table.index.len(), 50usize.div_ceil(INDEX_EVERY));
        for (k, v) in entries() {
            assert_eq!(table.get(&k).unwrap(), Some(v), "{k:?}");
        }
        assert_eq!(table.get(b"k001").unwrap(), None, "between two keys");
        assert_eq!(table.get(b"a").unwrap(), None, "before the first key");
        assert_eq!(table.get(b"z").unwrap(), None, "after the last key");
    }

    #[test]
    fn a_reopened_table_reads_the_same() {
        let tmp = TempDir::new("kv_unit_sst_open").unwrap();
        let table = SsTable::write(tmp.path(), 7, &entries(), sync_dir).unwrap();
        assert_eq!(table.path, SsTable::path_for(tmp.path(), 7));
        let again = SsTable::open(&table.path, 7).unwrap();
        assert_eq!(again.read_all().unwrap(), entries());
        assert!(
            !tmp.path().join("sst_000007.tmp").exists(),
            "the temporary name is gone"
        );
    }

    #[test]
    fn any_flipped_byte_is_refused() {
        let tmp = TempDir::new("kv_unit_sst_flip").unwrap();
        let table = SsTable::write(tmp.path(), 1, &entries(), sync_dir).unwrap();
        let good = fs::read(&table.path).unwrap();
        for at in (0..good.len()).step_by(37) {
            let mut bad = good.clone();
            bad[at] ^= 0x20;
            fs::write(&table.path, &bad).unwrap();
            assert!(
                matches!(SsTable::open(&table.path, 1), Err(KvError::Corrupt(_))),
                "byte {at}"
            );
        }
    }
}

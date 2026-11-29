//! The file-backed store: one checksummed frame per BATCH, written ahead of the in-memory index.
//!
//! A frame is `[len u32][crc32(len) u32][crc32(payload) u32][payload]`. `scan` reads frames from the start and
//! tells a torn end (safe to cut off) from damage (refused, and the file is left alone). A failed write or sync
//! poisons the store until it is reopened.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

use crate::store::{EventStore, MemStore, StoreError};
use crate::stored::{NewEvent, Stored};
use crate::util::crc32;

#[derive(Debug, PartialEq)]
pub(crate) enum Tail {
    Clean,
    /// an unfinished last write, safe to cut off
    Torn {
        at: u64,
    },
    /// bytes that no unfinished write explains: cutting here could lose acknowledged batches
    Damaged {
        at: u64,
    },
}

pub(crate) const HEADER: usize = 12;

pub(crate) fn frame(payload: &[u8]) -> Vec<u8> {
    let len = (payload.len() as u32).to_le_bytes();
    let mut out = Vec::with_capacity(HEADER + payload.len());
    out.extend_from_slice(&len);
    out.extend_from_slice(&crc32(&len).to_le_bytes());
    out.extend_from_slice(&crc32(payload).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

/// Scan frames from the start. Returns the whole good payloads, the bytes they take, and what follows them.
pub(crate) fn scan(bytes: &[u8]) -> (Vec<&[u8]>, usize, Tail) {
    let (mut recs, mut pos) = (vec![], 0usize);
    let zeros = |b: &[u8]| b.iter().all(|&x| x == 0);
    let word = |b: &[u8]| u32::from_le_bytes(b.try_into().expect("four bytes"));
    loop {
        let rest = &bytes[pos..];
        if rest.is_empty() {
            return (recs, pos, Tail::Clean);
        }
        let at = pos as u64;
        let end = if rest.len() < HEADER {
            return (recs, pos, Tail::Torn { at });
        } else if crc32(&rest[..4]) != word(&rest[4..8]) || word(&rest[..4]) == 0 {
            // a file that grew before its data arrived reads as zeros. Anything else here is damage
            let tail = if zeros(rest) {
                Tail::Torn { at }
            } else {
                Tail::Damaged { at }
            };
            return (recs, pos, tail);
        } else {
            HEADER + word(&rest[..4]) as usize // the length is trustworthy from here on
        };
        let Some(payload) = rest.get(HEADER..end) else {
            return (recs, pos, Tail::Torn { at });
        };
        if crc32(payload) != word(&rest[8..HEADER]) {
            // with nothing but zeros behind it, this is the last write: possibly only partly on disk
            let tail = if zeros(&rest[end..]) {
                Tail::Torn { at }
            } else {
                Tail::Damaged { at }
            };
            return (recs, pos, tail);
        }
        recs.push(payload);
        pos += end;
    }
}

/// What the store needs from a file, so that a test can make a write or a sync fail.
pub(crate) trait Device {
    fn append(&mut self, bytes: &[u8]) -> io::Result<()>;
    fn sync(&mut self) -> io::Result<()>;
}

impl Device for File {
    fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.write_all(bytes)
    }
    fn sync(&mut self) -> io::Result<()> {
        self.sync_data()
    }
}

/// File-backed store: WRITE-AHEAD (frame hits the file before the in-memory index changes). One frame = one batch, so
/// appending several events to a stream is atomic across crashes.
pub(crate) struct FileStore<D: Device = File> {
    mem: MemStore,
    pub(crate) file: D,
    sync_each: bool,
    /// a write or sync failed: what the file holds is unknown until it is read again
    poisoned: bool,
}

/// Rebuild the in-memory index from the bytes of a log. Returns it with the number of bytes to keep.
pub(crate) fn recover(bytes: &[u8]) -> io::Result<(MemStore, usize, Tail)> {
    let bad = |m: String| io::Error::new(io::ErrorKind::InvalidData, m);
    let (recs, valid, tail) = scan(bytes);
    if let Tail::Damaged { at } = tail {
        return Err(bad(format!(
            "the log is damaged at byte {at}; it was left as it is"
        )));
    }
    let mut mem = MemStore::default();
    for r in recs {
        let batch: Vec<Stored> = serde_json::from_slice(r).map_err(|e| bad(e.to_string()))?;
        mem.accepts(&batch).map_err(bad)?;
        mem.commit(batch);
    }
    Ok((mem, valid, tail))
}

impl FileStore<File> {
    pub(crate) fn open(path: &Path, sync_each: bool) -> io::Result<(Self, Tail)> {
        let existed = path.exists();
        let bytes = if existed { fs::read(path)? } else { vec![] };
        let (mem, valid, tail) = recover(&bytes)?; // an error here has changed nothing on disk
        if valid != bytes.len() {
            // drop the torn tail so new frames start on a clean boundary, and make the cut durable
            let file = OpenOptions::new().write(true).open(path)?;
            file.set_len(valid as u64)?;
            file.sync_all()?;
        }
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        if !existed {
            // a new file's NAME is durable only once its directory is synced
            let dir = path.parent().filter(|d| !d.as_os_str().is_empty());
            File::open(dir.unwrap_or(Path::new(".")))?.sync_all()?;
        }
        Ok((FileStore::over(mem, file, sync_each), tail))
    }
}

impl<D: Device> FileStore<D> {
    pub(crate) fn over(mem: MemStore, file: D, sync_each: bool) -> Self {
        FileStore {
            mem,
            file,
            sync_each,
            poisoned: false,
        }
    }

    /// group commit. A failed sync poisons the store like a failed write: trying again proves nothing
    pub(crate) fn sync(&mut self) -> Result<(), StoreError> {
        if self.poisoned {
            return Err(StoreError::Poisoned);
        }
        self.file.sync().map_err(|e| {
            self.poisoned = true;
            StoreError::Io(e)
        })
    }
}

impl<D: Device> EventStore for FileStore<D> {
    fn append(
        &mut self,
        stream: &str,
        expected: u64,
        events: Vec<NewEvent>,
    ) -> Result<Vec<Stored>, StoreError> {
        if self.poisoned {
            return Err(StoreError::Poisoned);
        }
        let batch = self.mem.prepare(stream, expected, events)?;
        if batch.is_empty() {
            return Ok(batch);
        }
        let payload = serde_json::to_vec(&batch).map_err(io::Error::other)?;
        if let Err(e) = self.file.append(&frame(&payload)) {
            self.poisoned = true; // part of the frame may be there: nothing may be written behind it
            return Err(e.into());
        }
        if self.sync_each {
            self.sync()?; // fsync per batch is the durable (slow) mode; the simulation batches syncs instead
        }
        self.mem.commit(batch.clone());
        Ok(batch)
    }
    fn read_stream(&self, stream: &str, after: u64) -> Vec<Stored> {
        self.mem.read_stream(stream, after)
    }
    fn read_all(&self, from: u64) -> &[Stored] {
        self.mem.read_all(from)
    }
    fn version(&self, stream: &str) -> u64 {
        self.mem.version(stream)
    }
    fn streams(&self) -> Vec<String> {
        self.mem.streams()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_scan_back_to_their_payloads() {
        let bytes = [frame(b"one"), frame(b"two!")].concat();
        let (recs, valid, tail) = scan(&bytes);
        assert_eq!(recs, vec![&b"one"[..], &b"two!"[..]]);
        assert_eq!((valid, tail), (bytes.len(), Tail::Clean));
    }

    #[test]
    fn a_cut_frame_is_a_torn_end_and_a_changed_byte_with_data_behind_it_is_damage() {
        let one = frame(b"one");
        let bytes = [one.clone(), frame(b"two")].concat();
        let (recs, valid, tail) = scan(&bytes[..bytes.len() - 1]);
        assert_eq!(
            (recs.len(), valid, tail),
            (
                1,
                one.len(),
                Tail::Torn {
                    at: one.len() as u64
                }
            )
        );
        let mut bad = bytes.clone();
        bad[HEADER] ^= 1; // the first payload's first byte
        assert_eq!(scan(&bad).2, Tail::Damaged { at: 0 });
    }
}

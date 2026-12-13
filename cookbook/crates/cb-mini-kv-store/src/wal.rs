//! The write-ahead log. Each record is a `[len][crc32][payload]` frame. Replay stops at the first torn or
//! zero-length frame and the tail is cut off; an append that fails half-way is cut back off too.

use std::fs;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;

use crate::error::{KvError, Result};
use crate::record::{Entry, crc32, decode_entry, encode_entry};

// ---------- write-ahead log ----------
pub(crate) struct Wal {
    file: File,
    pub(crate) len: u64, // the bytes of whole frames
    broken: bool,        // the file may hold something after `len`: nothing more may be appended
}

/// parse frames from the start; the first short or checksum-failing frame is the torn tail. Returns (entries, valid_len).
pub(crate) fn replay(bytes: &[u8]) -> Result<(Vec<Entry>, u64)> {
    let (mut out, mut pos) = (vec![], 0usize);
    while let Some(h) = bytes.get(pos..pos + 8) {
        let len = u32::from_le_bytes([h[0], h[1], h[2], h[3]]) as usize;
        let crc = u32::from_le_bytes([h[4], h[5], h[6], h[7]]);
        // No real record is empty. A zero-filled tail (left by some crashes) reads as len 0 and crc 0, and crc32(b"") IS 0,
        // so without this line it would pass the checksum, fail to decode, and the store could never be opened again.
        if len == 0 {
            break;
        }
        let Some(payload) = bytes.get(pos + 8..pos + 8 + len) else {
            break;
        };
        if crc32(payload) != crc {
            break;
        }
        // a frame with a VALID checksum that does not decode is a bug or real corruption, not a torn write: surface it
        out.push(decode_entry(payload, &mut 0)?);
        pos += 8 + len;
    }
    Ok((out, pos as u64))
}

impl Wal {
    pub(crate) fn open(path: &Path) -> Result<(Wal, Vec<Entry>)> {
        let bytes = match fs::read(path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
            Err(e) => return Err(e.into()),
        };
        let (entries, valid) = replay(&bytes)?;
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        file.set_len(valid)?; // chop the torn tail so new appends never follow garbage
        let wal = Wal {
            file,
            len: valid,
            broken: false,
        };
        Ok((wal, entries))
    }

    pub(crate) fn append(&mut self, key: &[u8], val: Option<&[u8]>) -> Result<()> {
        // one write keeps the frame contiguous; a real store would also sync_data() (group commit)
        self.append_with(key, val, |file, frame| file.write_all(frame))
    }

    /// `append` with the write passed in, so that a check can make it fail part-way
    pub(crate) fn append_with(
        &mut self,
        key: &[u8],
        val: Option<&[u8]>,
        write: impl FnOnce(&mut File, &[u8]) -> std::io::Result<()>,
    ) -> Result<()> {
        if self.broken {
            return Err(KvError::LogUnusable);
        }
        let mut payload = Vec::new();
        encode_entry(key, val, &mut payload);
        let mut frame = Vec::with_capacity(8 + payload.len());
        frame.extend((payload.len() as u32).to_le_bytes());
        frame.extend(crc32(&payload).to_le_bytes());
        frame.extend(payload);
        if let Err(e) = write(&mut self.file, &frame) {
            // part of the frame may be in the file. Replay would stop there and silently drop every LATER write, so cut it off now
            self.broken = self.file.set_len(self.len).is_err();
            return Err(e.into());
        }
        self.len += frame.len() as u64;
        Ok(())
    }

    pub(crate) fn reset(&mut self) -> Result<()> {
        if self.broken {
            return Err(KvError::LogUnusable);
        }
        // The truncation must be DURABLE before any later append. If the cut were lost in a crash while a later frame was
        // not, replay would see an old frame where the new log begins and revive a stale value over newer table data: a
        // state no prefix of the writes explains (found by cb-crash-consistency-fault-fs).
        if let Err(e) = self.file.set_len(0).and_then(|()| self.file.sync_all()) {
            self.broken = true; // the real length is unknown now
            return Err(e.into());
        }
        self.len = 0;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::TempDir;

    #[test]
    fn replay_stops_at_a_torn_frame() {
        let tmp = TempDir::new("kv_unit_wal_torn").unwrap();
        let path = tmp.path().join("wal.log");
        let (mut wal, entries) = Wal::open(&path).unwrap();
        assert!(entries.is_empty());
        wal.append(b"a", Some(b"1")).unwrap();
        let whole = wal.len;
        wal.append(b"b", None).unwrap();
        let bytes = fs::read(&path).unwrap();
        let (entries, valid) = replay(&bytes[..bytes.len() - 1]).unwrap();
        assert_eq!(
            (entries, valid),
            (vec![(b"a".to_vec(), Some(b"1".to_vec()))], whole)
        );
    }

    #[test]
    fn opening_cuts_the_tail_off_so_new_frames_follow_whole_ones() {
        let tmp = TempDir::new("kv_unit_wal_reopen").unwrap();
        let path = tmp.path().join("wal.log");
        let (mut wal, _) = Wal::open(&path).unwrap();
        wal.append(b"a", Some(b"1")).unwrap();
        drop(wal);
        let mut f = OpenOptions::new().append(true).open(&path).unwrap();
        f.write_all(&[9, 0, 0, 0, 1]).unwrap(); // half a header
        let (mut wal, entries) = Wal::open(&path).unwrap();
        assert_eq!(entries.len(), 1);
        wal.append(b"b", Some(b"2")).unwrap();
        drop(wal);
        assert_eq!(Wal::open(&path).unwrap().1.len(), 2);
    }

    #[test]
    fn a_reset_log_is_empty() {
        let tmp = TempDir::new("kv_unit_wal_reset").unwrap();
        let path = tmp.path().join("wal.log");
        let (mut wal, _) = Wal::open(&path).unwrap();
        wal.append(b"a", Some(b"1")).unwrap();
        wal.reset().unwrap();
        assert_eq!(wal.len, 0);
        assert_eq!(fs::read(&path).unwrap().len(), 0);
    }
}

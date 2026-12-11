//! The value log: an append-only file of checksummed records, with a head that grows and a tail that is reclaimed.

pub type Key = u64;

pub const HEADER: usize = 8 + 1 + 4;
/// Bytes of overhead around a value: the header and a 4-byte checksum.
pub const OVERHEAD: usize = HEADER + 4;
pub const BLOCK: u64 = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Put,
    Delete,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub key: Key,
    pub kind: Kind,
    pub value: Vec<u8>,
    /// Offset of the next record.
    pub next: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadError {
    /// The record runs past the end of the log: a write that was cut short.
    Torn,
    /// The checksum does not match.
    BadChecksum,
    /// The offset is before the tail: that part of the log was reclaimed.
    Freed,
}

fn crc(key: Key, kind: u8, value: &[u8]) -> u32 {
    let mut h = 0xcbf29ce484222325u64;
    let mut eat = |b: u8| {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    };
    key.to_le_bytes().into_iter().for_each(&mut eat);
    eat(kind);
    (value.len() as u32).to_le_bytes().into_iter().for_each(&mut eat);
    value.iter().for_each(|&b| eat(b));
    (h ^ (h >> 32)) as u32
}

#[derive(Clone, Default)]
pub struct Vlog {
    /// Absolute offset of `data[0]`: everything before it has been reclaimed.
    base: u64,
    data: Vec<u8>,
    /// Records ending at or before this offset survive a crash. Later bytes may survive in part.
    synced: u64,
    pub bytes_written: u64,
}

impl Vlog {
    pub fn end(&self) -> u64 {
        self.base + self.data.len() as u64
    }
    pub fn tail(&self) -> u64 {
        self.base
    }
    pub fn synced(&self) -> u64 {
        self.synced
    }
    /// Live-or-dead bytes currently stored.
    pub fn size(&self) -> u64 {
        self.data.len() as u64
    }

    pub fn append(&mut self, key: Key, kind: Kind, value: &[u8]) -> u64 {
        let off = self.end();
        let k = kind as u8;
        self.data.extend_from_slice(&key.to_le_bytes());
        self.data.push(k);
        self.data.extend_from_slice(&(value.len() as u32).to_le_bytes());
        self.data.extend_from_slice(value);
        self.data.extend_from_slice(&crc(key, k, value).to_le_bytes());
        self.bytes_written += (OVERHEAD + value.len()) as u64;
        off
    }

    pub fn sync(&mut self) {
        self.synced = self.end();
    }

    pub fn read(&self, off: u64) -> Result<Record, ReadError> {
        if off < self.base {
            return Err(ReadError::Freed);
        }
        let i = (off - self.base) as usize;
        if i + HEADER > self.data.len() {
            return Err(ReadError::Torn);
        }
        let key = u64::from_le_bytes(self.data[i..i + 8].try_into().unwrap());
        let k = self.data[i + 8];
        let len = u32::from_le_bytes(self.data[i + 9..i + 13].try_into().unwrap()) as usize;
        if i + OVERHEAD + len > self.data.len() {
            return Err(ReadError::Torn);
        }
        let value = self.data[i + HEADER..i + HEADER + len].to_vec();
        let stored = u32::from_le_bytes(self.data[i + HEADER + len..i + OVERHEAD + len].try_into().unwrap());
        if stored != crc(key, k, &value) || k > 1 {
            return Err(ReadError::BadChecksum);
        }
        let kind = if k == 0 { Kind::Put } else { Kind::Delete };
        Ok(Record { key, kind, value, next: off + (OVERHEAD + len) as u64 })
    }

    /// Reclaim everything before `off` (a hole punched in the file).
    pub fn discard_before(&mut self, off: u64) {
        let off = off.clamp(self.base, self.end());
        self.data.drain(..(off - self.base) as usize);
        self.base = off;
        self.synced = self.synced.max(off);
    }

    /// Power loss: the synced part survives, plus `keep_unsynced` bytes of what came after, cut wherever that falls.
    pub fn crash(&mut self, keep_unsynced: u64) {
        let keep = (self.synced + keep_unsynced).min(self.end());
        self.data.truncate((keep - self.base) as usize);
    }

    /// Drop a torn tail found by recovery.
    pub fn truncate_to(&mut self, end: u64) {
        self.data.truncate((end - self.base) as usize);
        self.synced = self.synced.min(end);
    }

    /// Flip one byte, for tests of the checksum.
    pub fn corrupt(&mut self, off: u64) {
        let i = (off - self.base) as usize;
        self.data[i] ^= 0x40;
    }
}

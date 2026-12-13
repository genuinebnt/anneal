//! A redo-only write-ahead log of full page images, one record per tree operation.
//!
//! Record: `len u32 | crc u32 | lsn u64 | count u32 | count * (page id u64, PAGE_SIZE image)`, where `len` counts the bytes
//! after the CRC and the CRC covers them. An operation appends ONE record holding every page it changed, then syncs, and only
//! then releases its latches. That makes each operation atomic and durable at the sync: after a crash, recovery replays whole
//! records and a torn tail fails its CRC and is ignored. No undo is needed because nothing uncommitted ever reaches the data
//! file: a dirty page is pinned and latched until its record is durable, and the pool asserts `page LSN <= durable LSN` before
//! it writes any page (the WAL rule). Real engines log deltas (physiological records) and group commits; images keep this
//! recipe short and make redo idempotent.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::page;
use crate::storage::{PAGE_SIZE, PageBuf, Storage};

pub struct Wal {
    storage: Arc<dyn Storage>,
    next_lsn: Mutex<u64>,
    /// Highest LSN known durable; shared with the buffer pool for the WAL-rule assertion.
    pub durable: Arc<AtomicU64>,
}

pub struct Record {
    pub lsn: u64,
    pub images: Vec<(u64, Box<PageBuf>)>,
}

pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

impl Wal {
    pub fn new(storage: Arc<dyn Storage>, first_lsn: u64) -> Self {
        Wal { storage, next_lsn: Mutex::new(first_lsn), durable: Arc::new(AtomicU64::new(first_lsn - 1)) }
    }

    /// Stamp the new LSN into every page, append one record, sync. The LSN is taken under the same lock as the append, so
    /// log order is LSN order, and two operations that touch one page (serialised by its latch) log it in latch order.
    pub fn commit(&self, pages: &mut [(u64, &mut PageBuf)]) -> u64 {
        let mut next = self.next_lsn.lock().unwrap();
        let lsn = *next;
        *next += 1;
        let mut body = Vec::with_capacity(12 + pages.len() * (8 + PAGE_SIZE));
        body.extend_from_slice(&lsn.to_le_bytes());
        body.extend_from_slice(&(pages.len() as u32).to_le_bytes());
        for (id, p) in pages.iter_mut() {
            page::set_lsn(p, lsn);
            body.extend_from_slice(&id.to_le_bytes());
            body.extend_from_slice(&p[..]);
        }
        let mut rec = Vec::with_capacity(8 + body.len());
        rec.extend_from_slice(&(body.len() as u32).to_le_bytes());
        rec.extend_from_slice(&crc32(&body).to_le_bytes());
        rec.extend_from_slice(&body);
        self.storage.log_append(&rec);
        self.storage.log_sync();
        self.durable.store(lsn, Ordering::SeqCst);
        lsn
    }

    /// Every intact record, in order. Stops at the first short or corrupt one (a torn tail).
    pub fn read_records(storage: &dyn Storage) -> Vec<Record> {
        let log = storage.log_read_all();
        let mut out = Vec::new();
        let mut at = 0;
        while at + 8 <= log.len() {
            let len = u32::from_le_bytes(log[at..at + 4].try_into().unwrap()) as usize;
            let crc = u32::from_le_bytes(log[at + 4..at + 8].try_into().unwrap());
            if len < 12 || at + 8 + len > log.len() {
                break;
            }
            let body = &log[at + 8..at + 8 + len];
            if crc32(body) != crc {
                break;
            }
            let lsn = u64::from_le_bytes(body[0..8].try_into().unwrap());
            let count = u32::from_le_bytes(body[8..12].try_into().unwrap()) as usize;
            if body.len() != 12 + count * (8 + PAGE_SIZE) {
                break;
            }
            let mut images = Vec::with_capacity(count);
            for i in 0..count {
                let o = 12 + i * (8 + PAGE_SIZE);
                let id = u64::from_le_bytes(body[o..o + 8].try_into().unwrap());
                let mut img = Box::new([0u8; PAGE_SIZE]);
                img.copy_from_slice(&body[o + 8..o + 8 + PAGE_SIZE]);
                images.push((id, img));
            }
            out.push(Record { lsn, images });
            at += 8 + len;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::MemStorage;

    #[test]
    fn records_round_trip_and_a_torn_tail_is_ignored() {
        let st = Arc::new(MemStorage::new());
        let wal = Wal::new(st.clone(), 1);
        let (mut a, mut b) = ([1u8; PAGE_SIZE], [2u8; PAGE_SIZE]);
        wal.commit(&mut [(3, &mut a), (4, &mut b)]);
        wal.commit(&mut [(3, &mut a)]);
        let recs = Wal::read_records(&*st);
        assert_eq!(recs.len(), 2);
        assert_eq!((recs[0].lsn, recs[1].lsn), (1, 2));
        assert_eq!(page::lsn(&recs[1].images[0].1), 2);
        // Cut the last record in half: only the first survives.
        let full = st.log_len();
        let cut = st.crash_at(0, 0);
        assert_eq!(cut.log_len(), 0);
        let mut log = st.log_read_all();
        log.truncate(full - 100);
        let torn = MemStorage::new();
        torn.log_append(&log);
        assert_eq!(Wal::read_records(&torn).len(), 1);
        // Flip one byte inside the first record: nothing survives.
        log[40] ^= 0xFF;
        let bad = MemStorage::new();
        bad.log_append(&log);
        assert_eq!(Wal::read_records(&bad).len(), 0);
    }

    #[test]
    fn crc32_known_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }
}

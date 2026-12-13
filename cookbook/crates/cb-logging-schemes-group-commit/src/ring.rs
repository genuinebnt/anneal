//! Part 3: the log buffer ring. Writers claim space with one atomic `fetch_add` on the LSN, copy their payload into a
//! ring of atomics and publish the header LAST (Release). The flusher consumes the contiguous completed prefix
//! (Acquire), and a writer waits when the ring is full.

use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) struct Ring {
    words: Vec<AtomicU64>,
    pub(crate) next_lsn: AtomicU64, // next free word offset = next LSN; claimed with fetch_add
    pub(crate) flushed: AtomicU64,  // everything below this LSN has been consumed by the flusher
}

const HDR_SHIFT: u32 = 16;

impl Ring {
    pub(crate) fn new(cap: usize) -> Ring {
        Ring {
            words: (0..cap).map(|_| AtomicU64::new(0)).collect(),
            next_lsn: AtomicU64::new(0),
            flushed: AtomicU64::new(0),
        }
    }

    /// Append a record: [header, payload...]. Returns its LSN. The header is written LAST with Release, so a flusher that
    /// sees the header (Acquire) also sees the payload.
    pub(crate) fn append(&self, payload: &[u64]) -> u64 {
        let len = payload.len() as u64 + 1;
        let lsn = self.next_lsn.fetch_add(len, Ordering::Relaxed); // atomic LSN allocation: no lock on the hot path
        let cap = self.words.len() as u64;
        while lsn + len > self.flushed.load(Ordering::Acquire) + cap {
            std::thread::yield_now(); // ring full: wait for the flusher (back-pressure)
        }
        for (i, &w) in payload.iter().enumerate() {
            self.words[((lsn + 1 + i as u64) % cap) as usize].store(w, Ordering::Relaxed);
        }
        self.words[(lsn % cap) as usize].store(len | ((lsn + 1) << HDR_SHIFT), Ordering::Release);
        lsn
    }

    /// Consume every contiguous completed record from `flushed`; returns the (lsn, payload) pairs.
    pub(crate) fn drain(&self, out: &mut Vec<(u64, Vec<u64>)>) -> usize {
        let cap = self.words.len() as u64;
        let mut at = self.flushed.load(Ordering::Relaxed);
        let start = at;
        loop {
            let h = self.words[(at % cap) as usize].load(Ordering::Acquire);
            if h >> HDR_SHIFT != at + 1 {
                break; // a hole: the writer that owns this LSN has not published yet
            }
            let len = h & ((1 << HDR_SHIFT) - 1);
            let payload = (1..len)
                .map(|i| self.words[((at + i) % cap) as usize].load(Ordering::Relaxed))
                .collect();
            out.push((at, payload));
            at += len;
        }
        self.flushed.store(at, Ordering::Release);
        (at - start) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_come_out_in_lsn_order_across_the_wrap() {
        let ring = Ring::new(8);
        let mut out = vec![];
        for i in 0..10u64 {
            let lsn = ring.append(&[i, i + 100]);
            assert_eq!(
                lsn,
                3 * i,
                "each record takes a header word and two payload words"
            );
            ring.drain(&mut out);
        }
        assert_eq!(out.len(), 10);
        assert!(
            out.iter()
                .enumerate()
                .all(|(i, (lsn, p))| *lsn == 3 * i as u64 && *p == vec![i as u64, i as u64 + 100])
        );
    }

    #[test]
    fn the_flusher_stops_at_an_unpublished_record() {
        let ring = Ring::new(16);
        ring.append(&[1]);
        // A writer has claimed the next LSNs but has not published its header yet.
        ring.next_lsn.fetch_add(3, Ordering::Relaxed);
        let mut out = vec![];
        assert_eq!(ring.drain(&mut out), 2);
        assert_eq!(
            ring.drain(&mut out),
            0,
            "the hole blocks everything after it"
        );
        assert_eq!(out, vec![(0, vec![1])]);
    }
}

//! The optimistic read protocol on its own, run millions of times, with each of its fences removed in turn. A writer makes
//! the version odd, writes eight words (each on its own line) with one value, then makes the version even. A reader that
//! saw the same even version before and after its reads must have seen eight equal words. Anything else is a protocol
//! failure, counted here.
//!
//! What a missing fence allows depends on the machine. x86-64 keeps stores in order with stores, and loads with loads, so
//! there the fences only restrain the compiler and the broken variants are very unlikely to fail at run time. Arm reorders
//! both. A count of zero proves nothing either way: it says this run did not see the reordering.

use std::sync::atomic::{fence, AtomicBool, AtomicU64, Ordering::*};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Protocol {
    /// `fence(Release)` after the version goes odd, `fence(Acquire)` before it is read again.
    Correct,
    /// The writer takes the version with `compare_exchange(Acquire)` and no fence: `Acquire` orders what follows after the
    /// load, not after the store of the odd value.
    NoWriterFence,
    /// The reader rechecks the version with no fence: the second load of the version may run before the loads of the words.
    NoReaderFence,
}

impl Protocol {
    pub const ALL: [Protocol; 3] = [Protocol::Correct, Protocol::NoWriterFence, Protocol::NoReaderFence];

    pub fn name(self) -> &'static str {
        match self {
            Protocol::Correct => "both fences",
            Protocol::NoWriterFence => "no writer fence",
            Protocol::NoReaderFence => "no reader fence",
        }
    }
}

const WORDS: usize = 8;

#[repr(align(128))]
#[derive(Default)]
struct Line(AtomicU64);

#[derive(Default)]
struct Record {
    version: Line,
    words: [Line; WORDS],
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Count {
    /// Reads whose two version loads agreed, so the reader believed them.
    pub accepted: u64,
    /// Accepted reads whose words were not all equal.
    pub torn: u64,
    pub writes: u64,
}

/// One writer and `readers` readers on `records` records for `time`.
pub fn run(protocol: Protocol, records: usize, readers: usize, time: Duration) -> Count {
    let table: Vec<Record> = (0..records).map(|_| Record::default()).collect();
    let stop = AtomicBool::new(false);
    std::thread::scope(|s| {
        let (table, stop) = (&table, &stop);
        let writer = s.spawn(move || {
            let mut writes = 0u64;
            while !stop.load(Relaxed) {
                for r in table {
                    let v = r.version.0.load(Relaxed);
                    // The only writer, so the exchange always succeeds; it is here because a real latch takes it so.
                    r.version.0.compare_exchange(v, v + 1, Acquire, Relaxed).expect("one writer");
                    if protocol != Protocol::NoWriterFence {
                        fence(Release);
                    }
                    writes += 1;
                    for w in &r.words {
                        w.0.store(writes, Relaxed);
                    }
                    r.version.0.store(v + 2, Release);
                }
            }
            writes
        });
        let hs: Vec<_> = (0..readers)
            .map(|t| {
                s.spawn(move || {
                    let mut c = Count::default();
                    let mut i = t;
                    while !stop.load(Relaxed) {
                        let r = &table[i % table.len()];
                        i += 1;
                        let v1 = r.version.0.load(Acquire);
                        if v1 & 1 == 1 {
                            continue;
                        }
                        let first = r.words[0].0.load(Relaxed);
                        let mut same = true;
                        for w in &r.words[1..] {
                            same &= w.0.load(Relaxed) == first;
                        }
                        if protocol != Protocol::NoReaderFence {
                            fence(Acquire);
                        }
                        if r.version.0.load(Relaxed) == v1 {
                            c.accepted += 1;
                            c.torn += u64::from(!same);
                        }
                    }
                    c
                })
            })
            .collect();
        let start = Instant::now();
        while start.elapsed() < time {
            std::thread::sleep(Duration::from_millis(1));
        }
        stop.store(true, Relaxed);
        let mut total = Count { writes: writer.join().expect("writer"), ..Count::default() };
        for h in hs {
            let c = h.join().expect("reader");
            total.accepted += c.accepted;
            total.torn += c.torn;
        }
        total
    })
}

//! Part 3's check: 8 threads push variable-size records through a small ring many times over; the flushed stream
//! must tile the LSN space with intact payloads in per-thread order.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use crate::ring::Ring;

pub fn ring_demo() {
    const THREADS: u64 = 8;
    const PER: u64 = 5000;
    let ring = Ring::new(1024); // far smaller than the traffic: wraps ~400 times
    let done = AtomicBool::new(false);
    let mut out: Vec<(u64, Vec<u64>)> = Vec::new();
    let start = Instant::now();
    std::thread::scope(|s| {
        let (ring, done) = (&ring, &done);
        let flusher = s.spawn(move || {
            let mut got = Vec::new();
            loop {
                let n = ring.drain(&mut got);
                if n == 0 {
                    if done.load(Ordering::Acquire)
                        && ring.flushed.load(Ordering::Relaxed)
                            == ring.next_lsn.load(Ordering::Relaxed)
                    {
                        break;
                    }
                    std::thread::yield_now();
                }
            }
            got
        });
        let writers: Vec<_> = (0..THREADS)
            .map(|t| {
                s.spawn(move || {
                    for i in 0..PER {
                        let n = 1 + (i % 5) as usize; // variable-size records
                        let payload: Vec<u64> =
                            (0..n as u64).map(|j| (t << 48) | (i << 8) | j).collect();
                        ring.append(&payload);
                    }
                })
            })
            .collect();
        writers.into_iter().for_each(|w| w.join().unwrap());
        done.store(true, Ordering::Release);
        out = flusher.join().unwrap();
    });
    // verify: contiguous LSNs, intact payloads, per-thread order preserved
    let mut expect_lsn = 0;
    let mut last_seq = vec![None::<u64>; THREADS as usize];
    for (lsn, p) in &out {
        assert_eq!(
            *lsn, expect_lsn,
            "records tile the LSN space without gaps or overlap"
        );
        expect_lsn += p.len() as u64 + 1;
        let (t, i) = (p[0] >> 48, (p[0] >> 8) & 0xff_ffff_ffff);
        assert_eq!(p.len() as u64, 1 + i % 5);
        assert!(
            p.iter()
                .enumerate()
                .all(|(j, &w)| w == (t << 48) | (i << 8) | j as u64),
            "payload intact"
        );
        assert!(
            last_seq[t as usize].is_none_or(|l| l + 1 == i),
            "one thread's records stay in order"
        );
        last_seq[t as usize] = Some(i);
    }
    assert_eq!(out.len() as u64, THREADS * PER);
    assert!(last_seq.iter().all(|l| *l == Some(PER - 1)));
    println!(
        "-- log ring: {THREADS} threads x {PER} variable records through a 1024-word ring: {} records, {} words, all intact ({:?})",
        out.len(),
        expect_lsn,
        start.elapsed()
    );
    assert!(expect_lsn > 1024 * 50, "the ring wrapped many times");
}

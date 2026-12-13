//! What a machine without NUMA but with two kinds of core has instead of sockets: clusters. On the M4 Pro there are two
//! clusters of 4 performance cores and one of 4 efficiency cores, each with its own second-level cache. A cache line that
//! two threads take in turn costs more when they sit on different clusters, and there is no pinning to say where they sit:
//! only a quality-of-service class, and a way to ask afterwards which cpu a thread was on.

use perf_measure::env::{current_cpu, set_qos, Qos};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU32, Ordering::*};
use std::time::Instant;

#[repr(align(128))]
#[derive(Default)]
struct Line(AtomicU32);

#[derive(Debug, Clone)]
pub struct PingPong {
    /// Nanoseconds for the line to go to the other thread and come back.
    pub round_ns: f64,
    /// The cpus each of the two threads was seen on.
    pub cpus: [BTreeSet<usize>; 2],
}

/// Two threads hand one cache line back and forth `rounds` times. `None` for a class leaves the thread as it is.
pub fn ping_pong(classes: [Option<Qos>; 2], rounds: u32) -> PingPong {
    let line = Line::default();
    let side = |me: usize| {
        let line = &line;
        move || {
            if let Some(q) = classes[me] {
                let _ = set_qos(q); // only macOS has classes; elsewhere the pair runs where the scheduler likes
            }
            let mut cpus = BTreeSet::new();
            let mut start = Instant::now();
            // The thread that is `me` waits for values of its parity and writes the next one.
            let mut next = me as u32;
            let mut spins = 0u32;
            while next < 2 * rounds {
                while line.0.load(Acquire) != next {
                    spins += 1;
                    if spins % (1 << 20) == 0 {
                        std::thread::yield_now(); // the partner may not be running
                    }
                    std::hint::spin_loop();
                }
                if next == me as u32 {
                    start = Instant::now(); // both threads are running: start the clock at the first hand-over
                }
                // Sample only in the second half: a thread that has just taken a new class may not have moved yet.
                if next >= rounds && next % 1024 < 2 {
                    cpus.extend(current_cpu());
                }
                line.0.store(next + 1, Release);
                next += 2;
            }
            (start.elapsed().as_nanos() as f64 / rounds as f64, cpus)
        }
    };
    std::thread::scope(|s| {
        let a = s.spawn(side(0));
        let b = s.spawn(side(1));
        let (round_ns, first) = a.join().expect("ping");
        let (_, second) = b.join().expect("pong");
        PingPong { round_ns, cpus: [first, second] }
    })
}

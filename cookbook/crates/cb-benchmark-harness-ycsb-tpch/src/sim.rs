//! Closed-loop and open-loop load against a simulated server, in virtual time (no sleeping, so the result is exact).

use perf_measure::histogram::Histogram;

/// What the server does: operation `i` takes `service_ns(i)` nanoseconds of server time.
pub fn closed_loop(n: usize, service_ns: impl Fn(usize) -> u64) -> Histogram {
    // The client sends the next request only after the previous reply, so it never queues and never sees waiting.
    let mut h = Histogram::new();
    for i in 0..n {
        h.record(service_ns(i));
    }
    h
}

/// Requests are meant to arrive every `interval_ns` whether or not the previous one has finished. Latency is measured from the
/// moment the request was *due*, so a stall is charged to every request that had to wait for it.
pub fn open_loop(n: usize, interval_ns: u64, service_ns: impl Fn(usize) -> u64) -> Histogram {
    let mut h = Histogram::new();
    let mut free_at = 0u64; // when the single server finishes the request in hand
    for i in 0..n {
        let due = i as u64 * interval_ns;
        let start = free_at.max(due);
        free_at = start + service_ns(i);
        h.record(free_at - due);
    }
    h
}

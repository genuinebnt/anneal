//! RECIPE 406 (distributed): clock synchronisation (Cristian, NTP, Berkeley, slew vs step) and W3C Trace Context
//! LEVEL: intermediate
//! Use in: timestamps you can compare across machines; propagating trace ids through service calls.   Run: cargo run --release -p cb-clock-sync-and-trace-context
//!
//! Two halves of "what happened when, across machines":
//!
//! (a) CLOCKS. Machines disagree about the time (offset) and the disagreement grows (drift, tens of ppm).
//!  * Cristian: ask a time server, add half the round trip to its answer. Error is exactly (d_req - d_resp)/2
//!    and never more than RTT/2 - min_one_way_delay.
//!  * NTP's four timestamps t1 (client send), t2 (server receive), t3 (server send), t4 (client receive):
//!    offset = ((t2-t1)+(t3-t4))/2 = O + (d_req-d_resp)/2 and delay = (t4-t1)-(t3-t2) = d_req+d_resp. Server
//!    processing time cancels. The error is HALF THE ASYMMETRY and is bounded by delay/2; it cannot be
//!    detected from the timestamps (two different worlds give identical t1..t4), which is why NTP keeps the
//!    sample with the smallest delay out of the last 8.
//!  * Berkeley: no reference clock; a coordinator polls everyone, drops outliers, averages the rest and tells
//!    each node a RELATIVE adjustment (so request delay never enters absolute time).
//!  * Applying a correction: STEPPING sets the clock at once and can make time run backwards (breaks
//!    timers, ordering, "elapsed = now - start"); SLEWING changes the clock rate by at most 500 ppm until the
//!    error is gone (monotonic, but 100 ms takes 200 s). NTP steps only above ~128 ms.
//!
//! (b) TRACE CONTEXT. The W3C `traceparent` header `version-traceid-parentid-flags` (`00-<32 hex>-<16 hex>-<2 hex>`)
//! carries the trace id and the caller's span id across process boundaries; `tracestate` carries vendor data
//! (comma separated `key=value`, newest first, max 32 members). Rules implemented and tested: lowercase hex
//! only, exact length for version 00, version ff forbidden, all-zero trace or parent ids invalid, unknown
//! higher versions accepted if the first four fields are well-formed (forward compatibility), and an invalid
//! header means the callee starts a NEW trace. A 5-service simulation propagates headers, each service
//! creates a child span, spans arrive at the collector in completion order (out of order), and the tree is
//! rebuilt from (span id, parent id) only.
//!
//! (c) CRITICAL PATH: the chain of spans that actually gated the end-to-end latency. Walk backwards from the
//! parent's end: the last-finishing child gates it; time between children is the parent's own (self) time;
//! then continue from that child's start. Parallel siblings that finished earlier are off the critical path.
//! The segments tile the root's duration exactly, which the simulation asserts for every trace.
//!
//! COMMON USES: OpenTelemetry, Jaeger and Zipkin propagate exactly this header (W3C Trace Context); distributed
//! databases use bounded clock error for timestamps (Spanner's TrueTime exposes the error interval; hybrid
//! logical clocks tolerate it); chrony/ntpd/PTP keep servers in sync; log correlation across microservices;
//! critical-path analysis is how "which service should I optimise" is answered in tracing UIs.
//! Read: Trace Context (W3C Recommendation)   https://www.w3.org/TR/trace-context/
//! Read: RFC 5905 Network Time Protocol Version 4   https://datatracker.ietf.org/doc/html/rfc5905
//! Read: Time, Clocks, and the Ordering of Events in a Distributed System (Lamport, 1978)
//!   https://lamport.azurewebsites.net/pubs/time-clocks.pdf

// Reading order: the clocks first (they stand alone), then trace context, the services that propagate it, and the
// tree and critical path the collector rebuilds from their spans. The checks come last.
pub mod checks;
mod clocks; // Cristian, NTP, Berkeley, and a clock that steps or slews
mod critical_path; // the trace tree from (span id, parent id), and the critical path through it
mod services; // five simulated services that propagate the headers and report spans
mod trace_context; // the traceparent and tracestate headers

pub use clocks::{cristian_exchange, ntp_exchange};
pub use trace_context::{TpError, TraceParent, TraceState};

/// The seeded generator (xorshift64*). Every random exchange, clock, header and service delay draws from it.
struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.next() % (hi - lo + 1)
    }
    fn irange(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % (hi - lo + 1) as u64) as i64
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
    fn nonzero_u64(&mut self) -> u64 {
        loop {
            let x = self.next();
            if x != 0 {
                return x;
            }
        }
    }
    fn nonzero_u128(&mut self) -> u128 {
        loop {
            let x = (self.next() as u128) << 64 | self.next() as u128;
            if x != 0 {
                return x;
            }
        }
    }
}

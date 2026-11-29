//! RECIPE 431 (network): discrete-event simulation of TCP congestion control (Reno, NewReno, CUBIC, simplified BBR) over a drop-tail bottleneck
//! LEVEL: advanced
//! Use in: understanding why transfers are slow, bufferbloat, tuning sysctls, building congestion control for QUIC/UDP protocols.   Run: cargo run --release -p cb-tcp-congestion-control-sim
//!
//! WHAT: a packet-level simulator in virtual microseconds. Topology: N senders -> one bottleneck link
//! (1000 packets/s = 10 Mbit/s at 1250 B/packet, a FIFO DROP-TAIL queue of B packets, optional random loss)
//! -> 20 ms propagation -> receivers -> 20 ms back (acks are never lost). Base RTT = 41 ms, so the
//! bandwidth-delay product (BDP) is about 41 packets; a buffer of one BDP is the classic rule of thumb.
//!
//! FLOW CONTROL vs CONGESTION CONTROL: flow control protects the RECEIVER: it advertises a window (rwnd, how
//! much buffer it has left) and the sender never has more than rwnd unacked. Congestion control protects the
//! NETWORK: the sender keeps its own window (cwnd) and learns the safe rate from loss/delay signals. The
//! sender may have min(cwnd, rwnd) packets in flight. Section 1 shows the receiver window capping a flow
//! at rwnd/RTT no matter how large cwnd grows.
//!
//! THE ALGORITHMS (all window-based, in packets):
//!  * SLOW START: cwnd += 1 per ack, i.e. doubles every RTT, until loss or ssthresh.
//!  * CONGESTION AVOIDANCE (AIMD): cwnd += 1/cwnd per ack = +1 per RTT; on loss halve. Additive increase and
//!    multiplicative decrease converge to a fair share (Chiu & Jain): equal flows end up equal.
//!  * FAST RETRANSMIT / FAST RECOVERY: 3 duplicate acks mean one packet was lost but later ones got through,
//!    so resend it at once and set ssthresh = flight/2 instead of waiting for the RTO and restarting at 1.
//!    RENO leaves recovery on the first new ack, so several losses in one window usually cost a timeout;
//!    NEWRENO stays in recovery until everything outstanding at loss time is acked, resending one hole per
//!    partial ack (RFC 6582).
//!  * CUBIC: after a loss (beta = 0.7) the window follows W(t) = C (t-K)^3 + Wmax: fast climb back, a plateau
//!    near the old maximum Wmax (K seconds later), then probing beyond it. Growth depends on elapsed time, not
//!    RTT, so long-RTT flows are not starved. Default in Linux.
//!  * BBR (simplified): model-based, not loss-based. Estimates bottleneck bandwidth (windowed max of delivery
//!    rate) and min RTT, paces at gain*btlbw and caps inflight at 2*BDP. STARTUP (gain 2.885) -> DRAIN ->
//!    PROBE_BW (gain cycle 1.25, 0.75, 1 x6). Omitted: ProbeRTT, app-limited handling, ack aggregation.
//!  * LOSS RECOVERY DETAIL: Reno runs without SACK (RFC 5681 baseline: one hole per RTT, timeouts on multi-loss);
//!    NewReno, CUBIC and BBR run with a SACK scoreboard (3 sack blocks per ack, a hole is lost when 3 packets
//!    above it are sacked, a retransmission outstanding for 2 RTTs is presumed lost), like every modern stack.
//!  * RTO: RFC 6298 estimator with exponential backoff and Karn's rule (see udp_sockets_reliable), with a 200 ms floor
//!    (the RFC says 1 s).
//!
//! METRICS: utilisation (delivered/capacity), mean queue length seen by arriving packets (BUFFERBLOAT: a deep
//! queue keeps the link full but adds latency), RTT inflation (mean RTT / base RTT), loss rate, Jain's fairness
//! index J = (sum x)^2 / (n sum x^2) (1 = perfectly equal). Asserted: slow start doubles per RTT, NewReno's sawtooth
//! halves the window on loss, equal-RTT NewReno flows share fairly, Reno's throughput follows Mathis' 1/sqrt(p) law.
//! The simulator is deterministic (seeded), so the numbers printed are reproducible.
//!
//! COMMON USES: Linux CUBIC/BBR tuning, QUIC congestion controllers (quinn, Google's QUIC), datacenter variants
//! (DCTCP), debugging bufferbloat (fq_codel/CAKE exist because of it), choosing buffer sizes for routers.
//! Read: RFC 5681 (TCP congestion control) https://www.rfc-editor.org/rfc/rfc5681 ; RFC 6582 (NewReno)
//! https://www.rfc-editor.org/rfc/rfc6582 ; RFC 9438 (CUBIC) https://www.rfc-editor.org/rfc/rfc9438 ;
//! RFC 6298 (RTO) https://www.rfc-editor.org/rfc/rfc6298 ; Mathis et al. 1997, "The Macroscopic Behavior of the
//! TCP Congestion Avoidance Algorithm"; Cardwell et al., "BBR: Congestion-Based Congestion Control" (ACM Queue 2016).

#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the simulator bottom up, each module using only the ones before it: bbr (the model-based algorithm's state),
// flow (one connection's state), sim (events and the bottleneck queue), growth (Reno and CUBIC windows), sender
// (sending, acks, timeouts and loss recovery), and report (run an experiment, summarise it, plot it). The experiments
// of the old report are in checks/.
mod bbr; // simplified BBR: bandwidth and min-RTT model, pacing, gain cycle
pub mod checks;
mod flow; // Algo and the per-connection state
mod growth; // slow start, AIMD, the CUBIC curve
mod report; // simulate, Report, Jain's index, the ASCII plot
mod sender; // try_send, on_ack, on_timeout: fast retransmit, NewReno, SACK
mod sim; // the event heap, the drop-tail bottleneck, the RTO timer

pub use flow::Algo;
pub use report::{Report, jain, plot, simulate};
pub use sim::Sim;

// The network every experiment runs on.
pub(crate) const ST: u64 = 1000; // microseconds to serialise one packet at the bottleneck (1000 packets/s)
pub(crate) const PROP: u64 = 20_000; // one-way propagation delay in microseconds
pub const BASE_RTT: f64 = (2 * PROP + ST) as f64; // microseconds
pub const LINK_PPS: f64 = 1e6 / ST as f64;

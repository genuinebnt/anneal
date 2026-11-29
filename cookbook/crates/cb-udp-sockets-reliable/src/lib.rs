//! RECIPE 430 (network): real UDP on loopback, socket options, then RELIABLE delivery built on a lossy datagram channel (stop-and-wait, Go-Back-N, Selective Repeat)
//! LEVEL: advanced
//! Use in: DNS/QUIC/game netcode/VoIP/discovery protocols, anything that needs TCP-like reliability without TCP's ordering or head-of-line blocking.   Run: cargo run --release -p cb-udp-sockets-reliable

//!
//! WHAT: Part 1 uses REAL sockets on 127.0.0.1 to show what UDP does and does not promise: each `send` is ONE
//! datagram and each `recv` returns exactly one (message boundaries are preserved, unlike TCP's byte stream);
//! a receive buffer smaller than the datagram silently TRUNCATES it (the tail is lost, not queued); `connect()`
//! on a UDP socket only sets a default peer and a source filter (no handshake); a full receive queue DROPS
//! datagrams (SO_RCVBUF is the only back-pressure there is). It also tours the socket options that matter:
//! SO_REUSEADDR / SO_REUSEPORT, SO_RCVBUF / SO_SNDBUF, TCP_NODELAY, SO_KEEPALIVE and the TCP listen backlog.
//! Multicast needs an interface and routing that macOS loopback may not provide, so the demo tries it with TTL 0
//! (never leaves the host) and prints what happened instead of asserting.
//!
//! Part 2 adds what UDP lacks. Real loss is hard to reproduce on loopback, so we SIMULATE a datagram channel
//! (seeded xorshift: loss, duplication, reordering through extra random delay) in virtual 1 ms ticks, and
//! build three classic ARQ protocols on top. All three use sequence numbers and a retransmission timer whose
//! timeout comes from RFC 6298: SRTT/RTTVAR (Jacobson/Karels), RTO = SRTT + 4*RTTVAR, exponential backoff on
//! timeout, and KARN'S RULE (never take an RTT sample from a retransmitted packet: the ack is ambiguous).
//!  * STOP-AND-WAIT: one packet in flight; throughput = 1 packet per RTT, however fat the pipe.
//!  * GO-BACK-N: window of N, receiver accepts only in-order and sends CUMULATIVE acks ("next expected");
//!    on timeout the sender resends the whole window: simple receiver, wasteful retransmissions.
//!  * SELECTIVE REPEAT: receiver buffers out-of-order packets in its window and acks each (SELECTIVE ack plus a
//!    cumulative field); the sender keeps a timer per packet and resends only what is missing.
//! Each must deliver exactly 5000 messages in order with no loss, no duplicates, under 30% loss in BOTH
//! directions (acks are lost too), 5% duplication and a little reordering. The table compares efficiency.
//!
//! TCP does this in the kernel; QUIC and many game/VoIP stacks redo it in user space over UDP, usually with
//! the improvements here: selective acks, per-packet numbers that never repeat (no retransmission ambiguity)
//! and a window controlled by congestion control (see tcp_congestion_control_sim).
//!
//! COMMON USES: QUIC (RFC 9000), DNS, DHCP, NTP, SNMP, WireGuard, game state sync, RTP/VoIP, service discovery
//! (mDNS/SSDP use multicast), TFTP (literally stop-and-wait over UDP), reliable-UDP libraries such as ENet.
//! Read: RFC 768 (UDP) https://www.rfc-editor.org/rfc/rfc768 ; RFC 6298 (RTO computation)
//! https://www.rfc-editor.org/rfc/rfc6298 ; RFC 793 (TCP) https://www.rfc-editor.org/rfc/rfc793 ;
//! Kurose & Ross, "Computer Networking: A Top-Down Approach", ch. 3 (rdt, GBN, SR).
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read Part 1 first: udp (a loopback socket with timeouts) and sys (the libc calls std lacks); its demos on real
// sockets are in checks/sockets.rs and checks/options.rs. Then Part 2 from the wire up: channel (the simulated lossy
// link), rto (the retransmission timer), protocol (what the three protocols share, and the receivers), the three
// senders, and harness (run one protocol and check what arrived).
mod channel; // Pkt, ChanCfg, Channel: loss, duplication, reordering in 1 ms ticks
pub mod checks;
mod go_back_n; // window of N, cumulative acks, resend the whole window
mod harness; // run, run_protocol, RunResult: the exact delivery oracle
mod protocol; // payload_of, the Sender and Receiver traits, the two receivers
mod rto; // RFC 6298 SRTT/RTTVAR, backoff
mod selective_repeat; // per-packet acks and timers, resend only what is missing
mod stop_and_wait; // one packet in flight
#[cfg(unix)]
mod sys; // setsockopt/getsockopt, SO_REUSEPORT bind, listen backlog
mod udp; // udp_local, is_timeout

pub use channel::{ChanCfg, Pkt};
pub use go_back_n::GoBackN;
pub use harness::{RunResult, run_protocol};
pub use protocol::{Sender, TxStats, payload_of};
pub use rto::{Rto, new_rto};
pub use stop_and_wait::StopAndWait;
pub use udp::{is_timeout, udp_local};

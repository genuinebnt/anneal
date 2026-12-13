//! RECIPE 432 (network): parsing and building packets from raw bytes: Ethernet/VLAN, ARP, IPv4/IPv6, TCP, UDP, ICMP, Internet checksum, fragmentation, pcap, flow table
//! LEVEL: advanced
//! Use in: packet capture tools, firewalls, load balancers, IDS, userspace network stacks (smoltcp-style), protocol test harnesses.   Run: cargo run --release -p cb-packet-parsing-checksums
//!
//! WHAT: a bounds-checked, zero-copy dissector. Each header type is a thin VIEW over `&[u8]`: `parse` validates
//! lengths ONCE (header present, IHL/data-offset sane, total length within the buffer) and the accessors then
//! read fixed offsets without copying. Anything inconsistent returns `ParseError`; nothing panics, which the
//! 30,000-input fuzz at the end checks. Stack handled: Ethernet II with 802.1Q/QinQ tags, ARP, IPv4 (IHL,
//! options, flags, fragment offset), IPv6 (extension-header chain), TCP (flags, MSS/WS/SACK/timestamp options),
//! UDP, ICMP and ICMPv6 echo.
//!
//! THE INTERNET CHECKSUM (RFC 1071): ones' complement of the ones' complement sum of 16-bit big-endian words
//! (odd trailing byte padded with 0). Properties used here: the sum is order-independent and can be folded
//! lazily (carries added back at the end); verifying = summing everything INCLUDING the checksum field and
//! getting 0xFFFF; RFC 1624 incremental update HC' = ~(~HC + ~m + m') patches a header when one word changes (TTL
//! decrement in a router) without re-summing. TCP/UDP/ICMPv6 checksums also cover a PSEUDO-HEADER (addresses,
//! protocol, length) so a segment delivered to the wrong host or protocol fails.
//!
//! FRAGMENTATION: IPv4 splits a datagram into fragments whose payload offsets are multiples of 8, all sharing
//! (src, dst, id, protocol); the last has MF=0. REASSEMBLY is attack surface: out-of-order and duplicate
//! fragments must work, but OVERLAPPING fragments with different bytes (teardrop, and the ambiguity IDS evasion
//! exploits) are rejected here by dropping the whole datagram; sizes past 65535 (ping of death), too many
//! fragments, and unbounded tables are capped. PCAP: the classic libpcap file (24-byte global header with a
//! magic that tells byte order and microsecond vs nanosecond timestamps, then 16-byte record headers).
//! FLOW TABLE: packets grouped by canonical 5-tuple with a simplified TCP state machine
//! (SYN -> SYN/ACK -> ACK -> FINs -> closed, RST), ignoring sequence validation and timers.
//!
//! COMMON USES: tcpdump/Wireshark dissectors, Suricata/Zeek-style monitors, Linux netfilter conntrack,
//! NAT devices (they patch addresses and ports with incremental checksum updates), software routers, smoltcp.
//! Read: RFC 1071 https://www.rfc-editor.org/rfc/rfc1071 ; RFC 1624 https://www.rfc-editor.org/rfc/rfc1624 ;
//! RFC 791 (IPv4) https://www.rfc-editor.org/rfc/rfc791 ; RFC 8200 (IPv6) https://www.rfc-editor.org/rfc/rfc8200 ;
//! RFC 793 (TCP) https://www.rfc-editor.org/rfc/rfc793 ; RFC 768 (UDP) https://www.rfc-editor.org/rfc/rfc768 ;
//! RFC 826 (ARP) https://www.rfc-editor.org/rfc/rfc826 ; RFC 792 (ICMP) https://www.rfc-editor.org/rfc/rfc792 ;
//! libpcap file format https://wiki.wireshark.org/Development/LibpcapFileFormat

// Read the modules from the bottom of the stack up: checksum (the arithmetic every layer shares), headers (the
// zero-copy views and their errors), builders (the same headers, written), dissect (a whole frame, layer by layer),
// then the stateful parts: reassembly (fragments back into datagrams), pcap (capture files) and flows (connections).
mod builders; // write headers with lengths and checksums filled in
mod checksum; // RFC 1071 sum, RFC 1624 update, the pseudo-header
mod dissect; // one frame -> a Pkt, plus the tcpdump-style line
mod flows; // the 5-tuple flow table and its TCP state machine
mod headers; // ParseError and the views: Ethernet, ARP, IPv4, IPv6, TCP, UDP
mod pcap; // libpcap files: writer and reader
mod reassembly; // IPv4 fragmentation and a bounded reassembler

pub mod checks;
pub mod corpus;

pub use builders::{eth_frame, ipv4_packet, tcp_segment, udp_datagram};
pub use checksum::{checksum, l4_verify};
pub use dissect::{IpInfo, Kind, L4, Pkt, describe, dissect};
pub use headers::{ParseError, TcpOpt};
pub use pcap::{PcapReader, PcapRecord, PcapWriter};
pub use reassembly::{Reasm, Reassembler, fragment_v4};

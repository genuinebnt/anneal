# cb-packet-parsing-checksums

A packet dissector that reads raw bytes without copying and never panics. It covers Ethernet with VLAN tags, ARP, IPv4
and IPv6, TCP, UDP and ICMP. Around it sit the Internet checksum, IPv4 fragment reassembly, pcap files and a flow table.

This was once a single 2,000-line example file. It is now a crate with one module per layer, so you can read one layer
at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the views, the
checksum and its properties, fragmentation as attack surface, pcap and the flow table.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-packet-parsing-checksums   # run every check and print a tcpdump-style summary
cargo test --release -p cb-packet-parsing-checksums  # the same checks, one test each, plus unit tests
```

## Reading order

Read the modules from the bottom of the stack up.

| File | What it holds |
|---|---|
| `src/checksum.rs` | The Internet checksum, RFC 1624's incremental update, and the TCP/UDP pseudo-header. |
| `src/headers.rs` | `ParseError` and the zero-copy views: Ethernet, ARP, IPv4, IPv6, TCP and UDP. |
| `src/builders.rs` | The same headers, written, with lengths and checksums filled in. |
| `src/dissect.rs` | One frame in, a `Pkt` out, layer by layer, plus the tcpdump-style `describe`. |
| `src/reassembly.rs` | Fragmenting a datagram, and a bounded reassembler that refuses overlaps. |
| `src/pcap.rs` | The classic libpcap file: a writer and a reader. |
| `src/flows.rs` | The flow table, keyed by a canonical 5-tuple, with a small TCP state machine. |

The checks have their own folders.

| File | What it holds |
|---|---|
| `src/corpus/scenario.rs` | The 20-frame synthetic capture, the seeded generator and the mutator the fuzz uses. |
| `src/checks/checksums.rs` | 1. Checksum vectors and the incremental update. |
| `src/checks/dissect.rs` | 2. Dissect the scenario, verify every checksum, catch corruption and mis-delivery. |
| `src/checks/reassembly.rs` | 3. Reassembly: the scenario, a property test, and the classic attacks. |
| `src/checks/pcap.rs` | 4. Pcap round trips, and the capture summary with its flow table. |
| `src/checks/fuzz.rs` | 5. Random, shaped and mutated packets and pcap files. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

The modules form a chain. `checksum` needs nothing, `headers` uses `checksum`, and every later module uses the ones
before it. The one exception is a unit test in `flows.rs`, which builds its packets with the corpus.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there. `checks::run` runs them
in the report's order and passes each line on as soon as its check has passed.

One seeded generator runs through the whole report: the incremental-update headers, the reassembly property test and
the fuzz all draw from it, in that order. That is why the report's counts never change. The tests start a fresh
generator for each check, so their random cases differ, but each property is checked all the same.

The capture summary writes the capture to a temporary file and reads it back. Each call uses its own file name,
because `cargo test` runs several checks at once in one process.

## What is public

Most of the crate is `pub(crate)`. The public API is what a user of a packet library would touch:

- `dissect`, `Pkt`, `Kind`, `IpInfo`, `L4`, `TcpOpt` and `describe`: frames in, decoded packets out.
- `ParseError`: every way a frame can be wrong.
- `checksum` and `l4_verify`.
- The builders `eth_frame`, `ipv4_packet`, `tcp_segment` and `udp_datagram`.
- `fragment_v4`, `Reassembler` and `Reasm`; `PcapWriter`, `PcapReader` and `PcapRecord`.
- `checks` and `corpus`: what the binary and the tests run.

The header views (`Eth`, `Ipv4`, `Tcp`, ...) stay private. They borrow the frame and read fixed offsets, and their
`parse` checks the lengths only once. So outside code works with the dissector's owned `Pkt` instead.

A few parsed fields are never read by the dissector, such as the Ethernet MAC addresses and the IPv4 DF flag. They are
marked `#[expect(dead_code)]` with a reason, so the compiler still warns about anything else that goes unused.

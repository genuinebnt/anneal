# cb-udp-sockets-reliable

UDP in two parts. Part 1 uses real sockets on 127.0.0.1 to show what UDP does and does not promise: one send is one
datagram, a short buffer truncates it, `connect` sets only a default peer, and a full receive queue drops. It also
tours the socket options that matter, through libc where std has no call for them.

Part 2 adds what UDP lacks. A seeded, simulated channel loses, duplicates and reorders packets. Three classic
protocols run over it: stop-and-wait, Go-Back-N and Selective Repeat, all with an RFC 6298 retransmission timer and
Karn's rule. Each must deliver 5000 messages exactly once and in order, even at 30% loss in both directions. A table
compares what that costs.

This was once a single 1,100-line example file. It is now a crate: Part 1's helpers in two modules, Part 2 in one
module per piece (the channel, the timer, each protocol, the harness), and the demos and checks in their own folder.
The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-udp-sockets-reliable   # Part 1 on real sockets, then Part 2's table
cargo test --release -p cb-udp-sockets-reliable  # the same checks, one test each, plus unit tests
```

A few numbers in Part 1 depend on the OS and on timing: how SO_REUSEPORT spreads 40 datagrams over two sockets,
the default buffer sizes, how many datagrams a 1 KB receive buffer keeps, how far the listen backlog is rounded up,
and whether loopback multicast arrives in time. The checks assert only what holds everywhere. Part 2 is seeded, so
its table is the same on every run.

## Reading order

Part 1 first, then Part 2 from the wire up.

| File | What it holds |
|---|---|
| `src/lib.rs` | The header, the module list and the public API. |
| `src/udp.rs` | Part 1. A loopback UDP socket with timeouts, and `is_timeout`. |
| `src/sys.rs` | Part 1, Unix only. `setsockopt` and `getsockopt`, a bind with SO_REUSEPORT, a listen backlog. |
| `src/channel.rs` | Part 2. `Pkt`, `ChanCfg` and the simulated channel: loss, duplication, reordering. |
| `src/rto.rs` | The RFC 6298 timer: SRTT, RTTVAR, RTO = SRTT + 4 RTTVAR, exponential backoff. |
| `src/protocol.rs` | What the protocols share: payloads, the `Sender` and `Receiver` traits, the two receivers. |
| `src/stop_and_wait.rs` | One packet in flight. |
| `src/go_back_n.rs` | A window, cumulative acks, and the whole window resent on timeout. |
| `src/selective_repeat.rs` | A window, an ack and a timer per packet, and only the missing ones resent. |
| `src/harness.rs` | `run` and `run_protocol`: drive a protocol to the end, then check what arrived. |

Then the checks.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks and `run`, which the binary calls. |
| `src/checks/sockets.rs` | Part 1: TCP against UDP boundaries, truncation, `connect`, broadcast and multicast. |
| `src/checks/options.rs` | Part 1: SO_REUSEPORT, SO_RCVBUF, SO_SNDBUF, TCP_NODELAY, SO_KEEPALIVE, the backlog. |
| `src/checks/reliable.rs` | Part 2: the RTO estimator, then the three protocols at 0, 10 and 30% loss. |
| `src/main.rs` | The binary: runs the checks in order and prints their lines. |
| `tests/checks.rs` | One test for each check, with Part 2's table rows pinned. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

Part 2's modules form a chain: `channel` and `rto` use nothing else, `protocol` uses both, each protocol uses
`protocol`, and `harness` uses them all. Part 1's modules use only std and libc.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read its output. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. Each returns
the lines it reports, and the binary prints them.

## Where the unsafe code is

Only in `src/sys.rs`, and only on Unix. Each `unsafe` block is one libc call with a `SAFETY` comment that says why
the pointers and lengths are valid. A descriptor is wrapped in a `UdpSocket` or `TcpListener` the moment it exists,
so it is closed on every error path.

## What is public

- Part 2: `ChanCfg` (its fields are the knobs), `Pkt`, the `Sender` trait, `TxStats`, `StopAndWait` and `GoBackN`
  with their constructors, `Rto` and `new_rto`, `payload_of`, and `run_protocol` and `RunResult`.
- Part 1: `udp_local` and `is_timeout`.
- `checks`, which the binary and the tests need.

The channel, its generator, the `Receiver` trait with its two receivers, `SelectiveRepeat` and the `run` they plug
into stay inside the crate: `run_protocol` puts them together, and it is how a caller runs Selective Repeat. `TMO`,
the timeout `udp_local` sets, stays inside too.

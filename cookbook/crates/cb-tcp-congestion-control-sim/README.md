# cb-tcp-congestion-control-sim

A packet-level simulator of TCP congestion control, in virtual microseconds. Senders share one bottleneck link with
a drop-tail queue. Four algorithms run on it: Reno, NewReno with SACK, CUBIC and a simplified BBR.

The report runs six experiments and asserts what each should show. The receiver window caps a flow. Slow start
doubles the window every round trip. NewReno's sawtooth halves the window at each loss. A deep buffer bloats the RTT
of the loss-based algorithms but not BBR's. Equal flows share fairly, and Reno's throughput follows Mathis' law.

Everything is seeded, so every number in the report is the same on every run.

This was once a single 1,100-line example file. It is now a crate: the engine, the connection state, the sender's
loss recovery, the window rules and BBR each have a module, and the experiments have their own folder. The behaviour
and the checks are the same as before. `src/lib.rs` keeps the original header, which explains every algorithm.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-tcp-congestion-control-sim   # run the six experiments: tables and cwnd plots
cargo test --release -p cb-tcp-congestion-control-sim  # the same experiments, one test each, plus unit tests
```

## Reading order

Read the simulator bottom up. Each module uses only the ones above it in the table: bbr, then flow, sim, growth and
sender, then report.

| File | What it holds |
|---|---|
| `src/lib.rs` | The header, the module list, the public API and the network's constants (link rate, delay, RTT). |
| `src/bbr.rs` | Simplified BBR: the bandwidth and min-RTT model, pacing and the gain cycle. It knows nothing of flows. |
| `src/flow.rs` | `Algo`, and one connection's state: windows, timers, the receiver, the SACK scoreboard, counters. |
| `src/sim.rs` | The event heap, the drop-tail bottleneck with random loss, sending a packet, the RTO timer. |
| `src/growth.rs` | Window growth outside recovery: slow start, AIMD, and the CUBIC curve. |
| `src/sender.rs` | What may be sent now, the timeout, and every ack: RTT samples, fast retransmit, NewReno, SACK. |
| `src/report.rs` | `simulate`: run an experiment and summarise it in a `Report`. Jain's index and the ASCII plot. |

Then the experiments.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of experiments and `run`, which the binary calls. |
| `src/checks/basics.rs` | Sections 1 to 3: flow control, slow start, and the NewReno sawtooth with its plot. |
| `src/checks/algorithms.rs` | Section 4: each algorithm through a 1-BDP buffer, a 10-BDP buffer and 1% random loss. |
| `src/checks/fairness.rs` | Sections 5 and 6: competing flows and Jain's index, then Reno against Mathis' law. |
| `src/main.rs` | The binary: runs the experiments in order and prints their lines. |
| `tests/checks.rs` | One test for each experiment, with some of the printed numbers pinned. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

## How the modules fit

`Sim` owns everything: the event heap, the queue and every `Flow`. Its methods are spread over three files, one
`impl Sim` block each: the engine in `sim.rs`, window growth in `growth.rs` and loss recovery in `sender.rs`. Rust
allows any number of `impl` blocks for one type, so each file holds one idea and all of them can reach the same
state.

BBR is different. Its model is a plain struct, `Bbr`, inside each `Flow`. On every new ack the sender hands it the
four numbers it needs (what is in flight, what has been delivered, and the delivered count and time when the acked
packet left), so `bbr.rs` depends on nothing else in the crate.

## Why the checks live in the library

The page tells readers to `cargo run` the simulator and read its tables and plots. So the binary has to run the
experiments, and the tests have to run the same ones. Both can only reach the library, so the experiments live in
`src/checks/`. Each returns the lines it reports, and the binary prints them. Each experiment seeds its own runs,
so a test sees exactly the numbers the binary prints.

## What is public

- `Algo`, `simulate` and `Report`. A `Report` is a plain summary, so its fields are public.
- `Sim`, which `simulate` returns. Its state stays inside the crate; the experiments read it from there.
- `jain` and `plot`, and the network's constants `BASE_RTT` and `LINK_PPS`. The serialisation time `ST` and the
  propagation delay `PROP` they are built from stay inside the crate.
- `checks`, which the binary and the tests need.

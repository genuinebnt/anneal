# cb-clock-sync-and-trace-context

Two halves of "what happened when, across machines".

- **Clocks.** Machines disagree about the time, and the gap grows. Cristian, NTP and Berkeley each estimate the
  offset in their own way, and a correction can step the clock or slew it.
- **Trace context.** The W3C `traceparent` and `tracestate` headers carry a trace across service calls. Five
  simulated services pass them on, and a collector rebuilds each trace's tree and finds its critical path.

This was once a single 1,090-line example file. It is now a crate with one module per idea, so you can read one
algorithm at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header:
the formulas, the header rules and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-clock-sync-and-trace-context   # run every check and print what each found
cargo test --release -p cb-clock-sync-and-trace-context  # the same checks, one test each, plus unit tests
```

The output is the same on every run. All delays, offsets and ids come from a seeded generator, so no real clock
or network is involved.

## Reading order

| File | What it holds |
|---|---|
| `src/lib.rs` | The header, the module list, the public API and the seeded generator. |
| `src/clocks.rs` | Cristian's and NTP's exchanges, the Berkeley round, and a software clock that steps or slews. |
| `src/trace_context.rs` | Strict parsing and printing of `traceparent`, and the `tracestate` list. |
| `src/services.rs` | Five services that read the headers, open a child span, call downstream and report the span. |
| `src/critical_path.rs` | The trace tree rebuilt from span ids, the critical path through it, and the tiling check. |

The clocks stand alone. The other three form a chain: the services use the headers, and the tree is built from the
services' spans.

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks the binary and the tests call. |
| `src/checks/clocks.rs` | 5000 random exchanges, the clock filter, Berkeley with a faulty clock, step against slew. |
| `src/checks/trace_context.rs` | A table of good and bad headers, a mutation fuzz, and the `tracestate` rules. |
| `src/checks/critical_path.rs` | A hand-built trace with a known path, then 600 simulated requests. |
| `src/main.rs` | The binary: runs the checks in order. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read what it prints. So the binary runs the checks, and the
tests run the same ones. Both can only reach the library, so the checks live in `src/checks/`. They print as they
go and panic with the old message when something is wrong.

## What is public

- `ntp_exchange` and `cristian_exchange`: one exchange, given the true offsets and delays, returns what the client
  would compute.
- `TraceParent`, with `parse`, `sampled` and `Display`. Its four fields are public: it is a plain record of the
  header, and a service builds the outgoing one from the incoming one.
- `TpError`, the reason a header was refused.
- `TraceState`, with `parse`, `set_front`, `header` and `keys`. Its list is private, so every change goes through
  the rules.
- `checks`, which the binary and the tests call.

The Berkeley round, the software clock, the services and the trace tree are crate-only. They take the crate's
seeded generator or the simulated spans, and only the checks drive them.

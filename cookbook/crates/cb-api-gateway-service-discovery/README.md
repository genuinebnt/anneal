# cb-api-gateway-service-discovery

The policy layer of an API gateway: deciding where a request goes, and when to stop sending it.

There are no sockets here. Everything runs on a virtual clock in whole milliseconds, with seeded latency and seeded
failures. So every threshold can be asserted exactly, and every run prints the same numbers. For real sockets, see
`reverse_proxy_load_balancer` and `http_client_resilience`.

A request meets the layers in this order:

1. **Route**: the longest matching path prefix, on whole segments.
2. **Deadline**: the client's remaining budget travels in a header, and each hop subtracts what it spent.
3. **Discover**: instances hold a TTL lease, probes eject and restore them, and generations shut out old processes.
4. **Balance**: random, round robin, least in-flight, power of two choices, or rendezvous hashing.
5. **Protect**: a circuit breaker per instance, a bulkhead, a retry budget, and hedging for idempotent reads.

A discrete-event simulation then runs the whole gateway for a virtual 10 seconds while instances fall sick.

This was once a single 1,070-line example file. It is now a crate with one module per decision, so you can
read one decision at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original
header: the layers, the breaker's subtlety, the retry arithmetic, and what to try next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-api-gateway-service-discovery   # every check, then the failure-injection table
cargo test --release -p cb-api-gateway-service-discovery  # the same checks, one test each, plus unit tests
```

## Reading order

| File | What it holds |
|---|---|
| `src/lib.rs` | The header, the module list, the public API and the seeded generator. |
| `src/routing.rs` | Layers 1 and 2: the segment trie router with its oracle, and deadline propagation. |
| `src/discovery.rs` | Layers 3 and 4: the TTL registry with probes and generations, and the balancers. |
| `src/protect.rs` | Layer 5: the circuit breaker with epochs, the retry budget, and hedging. |
| `src/gateway.rs` | All layers together on a virtual clock, with a fault plan and a report. |

The first three modules stand alone. `gateway.rs` uses all of them.

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks the binary and the tests call. |
| `src/checks/routing.rs` | The router against its oracle on 3000 random paths, and 2000 random call chains. |
| `src/checks/discovery.rs` | The registry at its exact thresholds, P2C against random, rendezvous hashing. |
| `src/checks/protect.rs` | The breaker's transitions and stale results, the budget's bound, hedging after p95. |
| `src/checks/gateway.rs` | Four fault scenarios, and the SLO-style invariants they must keep. |
| `src/main.rs` | The binary: runs the checks in order. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read its table. So the binary runs the checks, and the tests
run the same ones. Both can only reach the library, so the checks live in `src/checks/`. They print as they go and
panic with the old message when something is wrong.

## What is public

- `Router`, `Route` and `RouteError`: build a route table and look a request up. A route's fields are public: it is
  a line of configuration.
- `forward_budget`, `Headers` and `DEADLINE_HEADER`: forward what is left of the client's budget.
- `Registry`, with `register`, `heartbeat`, `deregister`, `probe` and `healthy`. The leases are private.
- `consistent_pick`: rendezvous hashing of a key to one of the candidates.
- `RetryBudget`, with `new`, `on_request` and `try_retry`.
- `checks`, which the binary and the tests call.

The balancers, the breaker, hedging and the simulation are crate-only. They take the crate's seeded generator, or
expose state only the checks need to read.

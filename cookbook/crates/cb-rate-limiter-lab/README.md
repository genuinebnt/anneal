# cb-rate-limiter-lab

A lab that runs six rate-limit algorithms on the same seeded traffic and prints what each one let through. It also
has a per-key limiter that forgets idle keys, and a concurrency limiter whose limit adapts to an overloaded backend.

No clock is ever read. Every `check` takes the time as an argument, so a run is exactly reproducible and takes
milliseconds.

This was once a single 870-line example file. It is now a crate, with one module for each family of limiters, so you
can read one algorithm at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original
header: what the lab compares, why, and how clocks that go back are handled.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-rate-limiter-lab   # run every check, then print the tables
cargo test --release -p cb-rate-limiter-lab  # the same checks, one test each, plus unit tests
```

One number changes from run to run: how many of the 40,000 tries the concurrency limiter granted. Eight real threads
race for four slots, so that count depends on the scheduler. The checks only assert what holds under any
interleaving: never more than four in flight, and no permit leaked.

## Reading order

Start with the trait, then the algorithms, then what wraps them.

| File | What it holds |
|---|---|
| `src/lib.rs` | The `Limiter` trait every algorithm implements, the lab's settings (10 requests per second) and the lineup. |
| `src/windows.rs` | Fixed window, sliding log and sliding counter: three ways to count requests in a window of time. |
| `src/buckets.rs` | Token bucket, leaky-bucket meter and GCRA: a burst, then a steady rate. All three decide alike. |
| `src/keyed.rs` | One limiter per key, with idle keys swept only once forgetting them cannot hand quota back. |
| `src/concurrency.rs` | A cap on requests in flight: RAII permits, and an AIMD limit packed with the count in one atomic. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks the binary and the tests call. |
| `src/checks/traffic.rs` | The seeded traffic patterns and the replay that measures the most requests let into any second. |
| `src/checks/edges.rs` | The edge cases: a clock that goes back, a burst of 0, eviction, state sizes, a limit lowered mid-admission. |
| `src/checks/lab.rs` | The tables and what they must show, GCRA against the token bucket, tenants, the concurrency limiter. |
| `src/main.rs` | The binary: runs the checks in order and prints what they return. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

The algorithm modules use nothing but the trait in `lib.rs`. Only the checks use more than one module.

## Why the checks live in the library

The page tells readers to `cargo run` the lab and read its tables. So the binary has to run the checks, and the tests
have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. Each returns the
lines it reports, and the binary prints them.

One check needs to reach inside: `check_limit_change_during_acquire` lowers the limit at the exact moment between an
admission's read and its write. It does that through `try_acquire_observed`, which is `pub(crate)`, so only code
inside the crate can call it.

## What is public

- `Limiter` and the six algorithms (`FixedWindow`, `SlidingLog`, `SlidingCounter`, `TokenBucket`, `LeakyMeter`,
  `Gcra`) with their constructors. Their fields are private.
- `lineup`, `LIMIT`, `WINDOW_MS` and `INTERVAL_MS`: the six, set up the way the tables use them.
- `KeyedLimiter`, `ConcurrencyLimiter` and `Permit`.
- `checks`, which the binary and the tests need.

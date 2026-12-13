# cb-polite-fetching

How to ask someone else's server for many pages without being a nuisance. It reads `robots.txt` after the main
rules of RFC 9309. It sends one request at a time to each host, with a gap between them, and it backs off on
failures. It never comes back before the time `Retry-After` asks for, and it sends a `User-Agent` that says who is
asking. When a host says no, it stops, and the stop stays.

This was once a single 1,100-line example file. It is now a crate with one module for each part, so you can read one
part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header, with the
limits of this example.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-polite-fetching   # run every check and print one line for each
cargo test --release -p cb-polite-fetching  # the same checks as tests, plus unit tests
```

It contacts no outside server. Time is a number passed in, so nothing sleeps, and the one network check talks to a
server on this machine.

## Reading order

Read the modules in the order a visit meets them. Each file uses only the files above it.

| File | Part |
|---|---|
| `src/robots.rs` | `robots.txt`: the groups that apply, pattern matching, the winning rule, and what to assume from the answer. |
| `src/headers.rs` | `Retry-After` read as seconds or a date, and a `User-Agent` built to say who is asking. |
| `src/pace.rs` | One host at a time: `before` says whether a request may go, `after` records the answer. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/robots.rs` | `robots.txt` rules, then the matcher against a plain one, and hostile files. |
| `src/checks/headers.rs` | `Retry-After` against the RFC and a calendar walk, and the `User-Agent` a server receives. |
| `src/checks/pace.rs` | Pacing, backoff and stopping, one rule at a time. |
| `src/checks/visits.rs` | 2000 pretend visits, judged by what the pretend site saw. |
| `tests/checks.rs` | The checks as tests, one each. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the crate. So the binary has to run the checks, and the tests have to run the
same ones. Both can only reach the library, so `src/checks/` lives there.

`./study.sh polite_fetching --blank` empties the bodies in the three parts and keeps the checks.

## What is public

Only `checks`, for the binary and the tests. The reader and the pacer are `pub(crate)`: they show the rules, and a
real crawler needs more (shared state across processes, `Crawl-delay`, sitemaps).

## Dependencies

reqwest (no default features) parses hosts and sends the one request, and tokio runs the local server. The versions
match the cookbook workspace.

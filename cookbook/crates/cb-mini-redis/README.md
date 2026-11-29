# cb-mini-redis

A small Redis server. It speaks RESP2 over TCP and knows 85 commands over five data types. It has key expiry, pub/sub,
transactions with WATCH, blocking pops, an append-only log and snapshots. A small async client comes with it, and every
check talks to the server through a real loopback socket.

This was once a single 6,700-line example file. It is now a crate, with one module for each stage, so you can read one
stage at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the
architecture, the concurrency model, the limits and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-mini-redis   # run every check, then a sample session and a throughput table
cargo test --release -p cb-mini-redis  # the same checks, one test each, plus unit tests
```

Without `--release` the checks also catch integer overflow. They are slower then.

## Reading order

Read the stages in the order a command travels: bytes off the socket, a command, the engine, the disk, the reply.

| File | Stage |
|---|---|
| `src/protocol.rs` | RESP2 frames, the incremental parser and the encoder. Every declared length is checked before it is trusted. |
| `src/clock.rs` | The clock trait (the checks use a manual clock) and a seeded random number generator. |
| `src/glob.rs` | The glob matcher behind KEYS, SCAN MATCH and PSUBSCRIBE. |
| `src/zset.rs` | The sorted set: a skip list with spans, so rank queries are O(log n). |
| `src/config.rs` | The settings, and the hook that lets a check watch or fail each call to the disk. |
| `src/engine.rs` | The values, the TTL index, the client state, the messages, and the `Engine` that owns them all. |
| `src/expiry.rs` | Lazy expiry on every lookup, and the active sampling cycle. |
| `src/dispatch.rs` | The executor: look up, gate, run and log each command; park and resume batches; the thread's loop. |
| `src/commands/mod.rs` | The command table: name, arity, whether it writes, and the handler. |
| `src/commands/strings.rs` | GET, SET, INCR, MGET, ... |
| `src/commands/keys.rs` | DEL, EXPIRE, TTL, TYPE, KEYS, RENAME, SCAN, ... |
| `src/commands/lists.rs` | LPUSH, LRANGE, LTRIM, and the blocking pops BLPOP and BRPOP. |
| `src/commands/hashes.rs` | HSET, HGET, HGETALL, HINCRBY, ... |
| `src/commands/sets.rs` | SADD, SMEMBERS, SINTER, SUNION, SDIFF, ... |
| `src/commands/zsets.rs` | ZADD, ZRANGE, ZRANGEBYSCORE, ZRANK, ZINCRBY, ... |
| `src/commands/pubsub.rs` | SUBSCRIBE, PSUBSCRIBE, PUBLISH into bounded queues. |
| `src/commands/transactions.rs` | MULTI, EXEC, DISCARD, WATCH. |
| `src/commands/server.rs` | PING, ECHO, INFO, COMMAND, DEBUG. |
| `src/snapshot.rs` | A copy of the data, as an RDB-style file with a checksum or as the commands that rebuild it. |
| `src/persistence.rs` | The append-only log: replay on start, append with an fsync policy, SAVE, BGSAVE, BGREWRITEAOF. |
| `src/server.rs` | The TCP server: one task per connection, one executor thread. |
| `src/client.rs` | The async client the checks and the demo use. |

The checks have their own folder. They are listed in about the order the binary runs them.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks the binary and the tests call. |
| `src/checks/support.rs` | Helpers: frame builders, a temporary folder, an in-memory server on a manual clock. |
| `src/checks/components.rs` | The glob matcher, the skip list and the parser, checked without a server. |
| `src/checks/regressions.rs` | Regression checks on an engine driven by hand: no sockets, no sleeps. |
| `src/checks/durability.rs` | Regression checks of every disk call, with injected failures. |
| `src/checks/golden.rs` | Byte-exact transcripts over a raw socket. |
| `src/checks/protocol.rs` | Inline, partial and malformed frames, pipelining, 50 clients at once. |
| `src/checks/model.rs` | The reference model: a naive second implementation. |
| `src/checks/generate.rs` | Random commands, and the run that compares the server with the model. |
| `src/checks/expiry.rs` | Lazy and active expiry, and SCAN. |
| `src/checks/blocking.rs` | BLPOP and BRPOP. |
| `src/checks/transactions.rs` | MULTI, EXEC and WATCH. |
| `src/checks/pubsub.rs` | Pub/sub. |
| `src/checks/persistence.rs` | The log and the snapshot: replay, rewrite, crash recovery, fsync policies. |
| `src/checks/bench.rs` | One executor against locked shards, and the throughput load generator. |
| `src/checks/session.rs` | The sample session and the throughput table. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

## How the modules fit together

`Engine` is one struct with one big set of methods. Those methods are spread over several files by topic: `dispatch.rs`,
`expiry.rs`, each file in `commands/`, and `persistence.rs` each add an `impl Engine` block. Rust allows any number of
them in one crate. They call each other freely, because a command can expire a key, wake a blocked client and add a
log record. That is the shape of one executor, not a tangle.

The other modules form a chain: each uses only modules before it in the reading order. `protocol`, `clock` and `glob`
use nothing else. `engine` uses `clock`, `zset` and `config`. `snapshot` and `server` come after `engine`, and `client`
uses only `protocol`.

## Why the checks live in the library

The page tells readers to `cargo run` the project and see every check pass. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. Each one
returns the lines it reports, and the binary prints them. The checks also reach inside the server (an engine driven by
hand, a hook on every disk call), which only code inside the crate can do.

## What is public

Most of the crate is `pub(crate)`: a stage is visible to the other stages, not to the outside world. The public API is
small.

- `start`, `Server` and `Config` run a server on a loopback port and shut it down.
- `Client` and `Frame` talk to it.
- `Clock`, `SystemClock` and `ManualClock` choose the time it sees. A `ManualClock` lets you test expiry without sleeping.
- `checks` and `command_count` are what the binary and the tests need.

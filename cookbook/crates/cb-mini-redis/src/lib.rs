//! CAPSTONE 15 (database): a mini Redis: RESP2 over TCP, five data types, expiry, pub/sub, transactions, AOF + snapshots
//! LEVEL: capstone
//! Use in: any in-memory data server, cache/queue/leaderboard backends, protocol servers with persistence; combines tokio sockets, skip lists, WAL-style logs, model tests.   Run: cargo run --release -p cb-mini-redis (without --release it also checks integer overflow)
//!
//! ARCHITECTURE
//! ```text
//!   TCP clients (tokio, one task per connection)                 ONE executor thread (std::thread, owns ALL data)
//!  +----------------------------+  Msg::Req{cmds, oneshot}   +-----------------------------------------------------+
//!  | read -> incremental RESP   |--------------------------->| crossbeam channel -> drain queued msgs (group commit)|
//!  | parse ALL buffered cmds    |                            |   dispatch: subscriber gate / MULTI queue / execute  |
//!  | (pipelining, inline, limits|<---- BatchReply (frames) --|   Engine { BTreeMap<key,Value>, Expires, watchers,   |
//!  |  protocol error => -ERR +  |      sent AFTER the AOF     |            pub/sub tables, blocked-client FIFOs }    |
//!  |  close) -> ONE write       |  write (always: + fsync)    |   then: append AOF records (fsync policy), reply     |
//!  |  select! { socket read,    |<--- bounded mpsc push ------|   PUBLISH -> try_send into each subscriber's queue   |
//!  |   push queue, kill, stop } |     (full queue => kill)    |   tick every 10 ms: BLPOP timeouts, active expiry,   |
//!  +----------------------------+                            |   everysec fsync;  BGSAVE/BGREWRITE on helper threads|
//!                                                            +-----------------------------------------------------+
//!   Value::{Str, List(VecDeque), Hash(BTreeMap), Set(BTreeSet), ZSet{HashMap member->score + SkipList with spans}}
//!   Persistence: appendonly.aof (RESP commands, replayed on start) and dump.mrdb (binary + CRC32); both put in place by rename.
//! ```
//! WHAT: a server that speaks a subset of Redis (85 commands over RESP2) and a small async client in one file; the socket
//! tests use real loopback connections, and `redis-cli` itself has not been tried against it. WHY: Redis is the best small
//! study of how a database trades generality for speed: one thread, one in-memory structure per type, a text protocol, and
//! a log for durability. HOW:
//!  * CONCURRENCY MODEL (chosen: single-threaded executor, like real Redis). Connection tasks only do I/O and parsing; every
//!    command runs on one thread, so each command, MULTI/EXEC block and BLPOP wake-up is trivially atomic and the AOF order is the
//!    execution order. No per-key locks, no lock ordering, no torn multi-key commands (SINTER, RENAME, EXEC). The alternative,
//!    a sharded store with one lock per shard, can run single-key commands on several cores at once, but makes every
//!    multi-key command and transaction a lock-ordering problem. The file ends with a small benchmark without sockets. In one
//!    run on one machine, with one thread, a channel round trip per op was ~20x slower than an uncontended lock, and 64 ops
//!    per trip closed much of the gap; it did not show sharding paying off (8 threads on 16 locks were slower than 1 thread).
//!    Replies are released only after the AOF write, and queued requests share one fsync (group commit).
//!  * RESP2 parsing is incremental (`Ok(None)` = need more bytes), every declared length is untrusted and checked BEFORE
//!    waiting for or allocating the bytes, one command is capped at 4 MiB, and a protocol error replies
//!    `-ERR Protocol error: ...` then closes. Line ends are removed from error replies, which quote client input.
//!  * EXPIRY: lazy (every command that looks a key up checks its deadline; KEYS and SCAN skip expired keys) plus ACTIVE: each
//!    cycle samples 20 random keys that have a TTL (a Vec + position map gives O(1) random choice), deletes the expired, and
//!    repeats while more than 25% were expired. DBSIZE still counts keys nobody has reclaimed. The clock is a trait, so tests
//!    drive time with `ManualClock`. Expiry is logged as an explicit DEL, and replay deletes nothing because of its own
//!    clock: a deadline that passed while the server was down takes effect after the replay.
//!  * BLOCKING POPS: a paused batch is parked with its remaining commands; waiters per key are a FIFO queue; a push wakes the
//!    oldest waiter first once the pushing batch has finished, and the woken batch resumes, so its replies stay in order.
//!  * PUB/SUB: subscriber mode is per-connection state; messages are pushed through a BOUNDED queue (bounded in frames, not
//!    bytes), so a reader that stops reading is disconnected when it fills.  TRANSACTIONS: WATCH registers the client on keys;
//!    any write or expiry marks it dirty; EXEC then answers nil.  PERSISTENCE: AOF with always/everysec/no, background
//!    rewrite (snapshot + buffered tail), torn-tail truncation on replay (other damage that parsing or replay can see
//!    refuses to start), and an RDB-style snapshot with a checksum. If a write or sync of the log fails, the server drops
//!    the unconfirmed replies and its executor stops.
//! LIMITS (a teaching server, not for real data):
//!  * Durability is untested against power cuts: tests cut the log file and restart the server in the same process. The
//!    code calls fsync on files and their directory (Rust's std uses F_FULLFSYNC on macOS; what a drive then keeps is its
//!    own promise). Checks watch the sync calls and inject failures into most of them; the file sync before a
//!    snapshot or rewritten log is renamed is only seen to be called. No check shows that data survives. A failed append is made with a read-only handle; no partial or full-disk write is
//!    tried. The AOF has no per-record checksum: damage that still reads as valid commands, or a length damaged so that
//!    the rest looks unfinished, is replayed or cut off without an error.
//!  * Memory is not bounded: no maxmemory, no limit on clients, value size, MULTI queue, subscriptions or reply size.
//!    A command that arrives in pieces is parsed again from its start each time. Long commands (KEYS, big ranges,
//!    snapshot cloning, SAVE, the end of a rewrite) stall every client. Shutdown does not wait for a background save.
//!  * Differences from Redis: single database, RESP2 only, no replication/eviction/Lua/ACL, BGSAVE clones instead of fork(),
//!    hash/set replies are sorted (Redis: unspecified order). Blocked clients are served after the pushing pipeline batch,
//!    so a later pop in that batch can take the element first. A message published just before UNSUBSCRIBE may arrive after
//!    its confirmation. SAVE and BGSAVE are refused inside MULTI. Deadlines follow the system clock, which can jump.
//! COMMON USES: Redis is used as a cache (GET/SET with TTL), a session store, a job/message queue (lists, BLPOP), a rate limiter
//! (INCR + EXPIRE), a leaderboard (sorted sets), and a lightweight pub/sub bus; MULTI/WATCH give optimistic transactions.
//! Read: https://redis.io/docs/latest/develop/reference/protocol-spec/ https://redis.io/docs/latest/commands/ https://redis.io/docs/latest/operate/oss_and_stack/management/persistence/ https://redis.io/docs/latest/develop/interact/pubsub/

#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in the order a command travels. protocol turns bytes into commands; clock, glob and zset are the
// building blocks; engine holds the data; expiry and dispatch run it; commands/ has one file per data type; snapshot and
// persistence make it durable; server and client put it on a socket. The checks are in checks/.
mod clock; // the clock trait (tests use a manual clock) and a seeded rng
mod commands; // the command table and one file of handlers per data type
mod config; // settings and the disk-call hook
mod dispatch; // the executor: lookup, gating, batches, blocking, the run loop
mod engine; // values, the TTL index, client state, messages and the Engine that owns them
mod expiry; // lazy and active expiry
mod glob; // KEYS / SCAN MATCH / PSUBSCRIBE patterns
mod persistence; // the append-only log, SAVE, BGSAVE, BGREWRITEAOF
mod protocol; // RESP2 frames, the incremental parser, the encoder
mod server; // one task per connection, one executor thread
mod snapshot; // snapshots: RDB-style file and rewrite source
mod zset; // the skip list with spans behind sorted sets

mod client; // the async client the checks and the demo use

pub mod checks;

pub use client::Client;
pub use clock::{Clock, ManualClock, SystemClock};
pub use config::Config;
pub use protocol::Frame;
pub use server::{Server, start};

/// How many commands the server knows (the length of the command table).
pub fn command_count() -> usize {
    commands::TABLE.len()
}

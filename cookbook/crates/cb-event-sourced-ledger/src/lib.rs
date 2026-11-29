//! CAPSTONE 10 (database): an event-sourced bank ledger with CQRS projections, snapshots, upcasters and an outbox
//! LEVEL: capstone
//! Use in: any system that must explain HOW it reached its state (finance, inventory, audit-heavy domains); also the core idea behind database logs.   Run: cargo run --release -p cb-event-sourced-ledger
//!
//! WHAT: state is never stored, only the facts that produced it. The EVENT STORE is append-only, has one totally ordered global
//! log plus a version counter per stream, and `append(stream, expected_version, events)` fails with a Conflict when another
//! writer got there first (optimistic concurrency, no locks). Two stores share one trait: in memory, and file-backed with one
//! checksummed frame per BATCH, so a torn write loses a whole batch, never half of one. A frame is
//! [len u32][crc32(len) u32][crc32(payload) u32][payload]: the second field says whether the length itself can be believed.
//! A torn END is cut off; damage with more data behind it makes `open` fail and leaves the file alone. After a failed write or
//! sync the store takes no more writes until it is reopened.
//! COMMAND SIDE: `decide(state, command) -> Result<Vec<Event>, DomainError>` is pure; `evolve(state, event) -> state` is
//! pure and total (an event is a fact that already happened, so it must never fail). Commands carry an id; the aggregate
//! remembers the ids it has seen with a fingerprint of the command, so a retry is a no-op and a DIFFERENT command under a
//! used id is refused. A rejection decided on stale state is reported as a conflict, never as the answer. SNAPSHOTS every N events bound replay cost
//! and are only an optimisation: snapshot + tail must equal full replay (asserted).
//! QUERY SIDE (CQRS): read models (balances, daily totals, top spenders) subscribe to the global log with a CHECKPOINT. They
//! are disposable: rebuilding from position 0 must give exactly the incrementally maintained model (asserted).
//! EVOLUTION: events live forever, so old shapes are kept as stored and UPCAST on read (v1 -> v2) instead of rewriting history.
//! UNDO: a mistake is corrected by a compensating event (`Reversed`), never by deleting; the audit trail stays complete.
//! OUTBOX: events to publish to the outside world are recorded in the same log as the state change (one atomic write), and a
//! relay delivers them AT LEAST ONCE (acks get lost); the consumer dedupes by event id, giving effectively-once.
//! TRANSFERS span two aggregates, which a single-stream append cannot make atomic. So a transfer is two commands: the source
//! emits `TransferredOut`, a reactor (process manager) later sends `ReceiveTransfer` to the target with a command id made
//! from the log position of that event (unique per transfer, and the same on every redelivery). A target that cannot take
//! the money (never opened, or its balance would overflow) makes the reactor send it back to the source. Money is conserved
//! as: balances + in-flight (out - in) == external net.
//! LIMITS: snapshots, projection checkpoints, outbox acks and the consumer's seen-set live in memory only. An account keeps
//! every command id and reversible amount for ever, and each load clones them. One process owns the file: nothing locks it.
//! Damage to the data of the very LAST frame cannot be told apart from a torn write, so it is cut off. A cut or zeroed
//! tail can silently remove several acknowledged batches. Zeros before the length and its check are complete are
//! refused as damage. After a failed sync the batch may
//! still be there on reopen, so a caller must retry with the same command id. Rejected commands are not remembered.
//! HOW (verification): seeded xorshift drives several writers whose load / commit steps are interleaved deterministically
//! (so stale reads and conflicts really happen), a flaky reactor and relay, then checks every invariant. Finally the file
//! store is truncated mid-batch, reopened, and reprojected.
//! COMMON USES: bank and payment ledgers, order and inventory systems, audit trails, undo history, debugging by replay.
//! Real-world: EventStoreDB, Axon, Marten (.NET), Kafka log + Kafka Streams as projections, DynamoDB Streams, the
//! transactional-outbox pattern with Debezium; double-entry accounting is the oldest event-sourced system.
//! Read: https://martinfowler.com/eaaDev/EventSourcing.html , https://martinfowler.com/bliki/CQRS.html ,
//! https://microservices.io/patterns/data/transactional-outbox.html and
//! https://martin.kleppmann.com/2012/12/05/schema-evolution-in-avro-protocol-buffers-thrift.html

// Read the modules in the order the data flows: util, then domain (decide and evolve), stored (the envelope and
// upcasting), store and file_store (where events live), ledger (the command side), projections (the query side),
// reactor and outbox (what happens after a commit), and sim, which runs it all with many writers at once.
mod domain; // events, commands, the account, decide and evolve
mod file_store; // checksummed frames, torn ends and damage, write-ahead
mod ledger; // load + decide + append, idempotency, snapshots
mod outbox; // at-least-once relay and a deduping consumer
mod projections; // read models with a checkpoint (CQRS)
mod reactor; // the process manager that finishes transfers
mod sim; // interleaved writers and the invariants of a run
mod store; // the EventStore trait and the in-memory store
mod stored; // the stored envelope, schema numbers and upcasting
mod util; // seeded RNG, CRC-32, FNV-1a

pub mod checks;
pub mod demos;

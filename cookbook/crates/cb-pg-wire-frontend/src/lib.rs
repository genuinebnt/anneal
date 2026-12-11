//! RECIPE 4107 (database): the PostgreSQL wire protocol, as a server in front of a SQL engine.
//! LEVEL: advanced
//! Use in: putting a `psql`/driver-compatible front end on any engine; understanding what a database driver actually says to a
//! server; debugging a connection with a packet capture.   Run: cargo run --release -p cb-pg-wire-frontend
//!
//! WHAT: protocol version 3 of the PostgreSQL frontend/backend protocol, enough that the real `psql` connects to it and runs queries.
//! * `msg.rs`: the byte formats. Every message is a tag byte, a big-endian length that counts itself, and a body; the startup message
//!   has no tag. The reader checks every length before allocating and never reads past a message body.
//! * `session.rs`: the state machine of one connection: SSL refusal, startup parameters, optional cleartext password, the SIMPLE
//!   query protocol (one `Query` message, many statements, one `ReadyForQuery`), the EXTENDED protocol (Parse, Bind, Describe,
//!   Execute, Close, Sync) with `$n` parameters, the transaction-status byte (I, T, E), and error recovery: after an error in the
//!   extended protocol the server discards messages until `Sync`.
//! * `engine.rs`: the interface to a database and an adapter for `cb-tiny-sql-engine`, with SQLSTATE codes for its errors.
//! * `server.rs`: a TCP server, one thread per connection, one thread that owns the engine.
//!
//! Tested three ways: byte-level unit tests with known messages, whole-session tests that feed a recorded client script to a session
//! and decode every reply, and the real `psql` binary against a live socket (skipped if `psql` is not installed).
//!
//! COMMON USES: every PostgreSQL-compatible database re-implements this: CockroachDB, YugabyteDB, QuestDB, Materialize, DuckDB's
//! pg server extensions, pgbouncer and pgcat (which sit in the middle of it), Neon's proxy.
//! Read: https://www.postgresql.org/docs/current/protocol.html ,
//! https://www.postgresql.org/docs/current/protocol-message-formats.html and https://www.postgresql.org/docs/current/errcodes-appendix.html
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

pub mod engine;
pub mod msg;
pub mod server;
pub mod session;

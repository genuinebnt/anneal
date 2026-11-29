//! The checks. The demo binary runs every one of them before it prints its report, and `cargo test` runs each as its
//! own test (`tests/checks.rs`). A check panics with a message that says what went wrong. On success it returns the
//! lines of its report.

// The order of the binary's steps: the parts without a server, the regression checks, then the server over sockets
// (transcripts, protocol, the model test, each feature), then persistence, and last the benchmarks and the demo session.
mod bench; // one executor vs locked shards, and the throughput load generator
mod blocking; // BLPOP and BRPOP
mod components; // glob, skip list, RESP parser
mod durability; // regression checks of every disk call
mod expiry; // lazy and active expiry, SCAN
mod generate; // random commands and the model run
mod golden; // byte-exact transcripts
mod model; // the naive reference implementation
mod persistence; // AOF and snapshot
mod protocol; // inline, partial and malformed frames, pipelining, many clients
mod pubsub; // pub/sub
mod regressions; // an engine driven by hand
mod session; // the demo session and throughput table
mod support; // helpers the checks share
mod transactions; // MULTI, EXEC, WATCH

/// The lines a check prints in the demo's report.
pub type Report = Vec<String>;

pub use bench::bench_models;
pub use blocking::t_blocking;
pub use components::{t_glob, t_resp_parser, t_skiplist};
pub use durability::t_server_shutdown_failure;
pub use expiry::{t_expiry, t_scan};
pub use generate::model_run;
pub use golden::t_golden;
pub use persistence::{t_aof, t_rdb};
pub use protocol::{t_concurrent_incr, t_pipeline, t_protocol};
pub use pubsub::t_pubsub;
pub use regressions::t_regressions;
pub use session::t_session_and_bench;
pub use transactions::t_transactions;

/// The unit tests in the stage modules drive an engine by hand too.
#[cfg(test)]
pub(crate) use regressions::Direct;

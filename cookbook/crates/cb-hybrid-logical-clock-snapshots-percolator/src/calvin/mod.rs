//! CALVIN: agree on the ORDER of transactions first, then execute deterministically. Every replica reaches the same
//! state with no vote and no deadlock, and a crashed replica replays its input log.

mod lock_manager; // per-key FIFO queues, granted in sequence order
pub(crate) mod procedures; // the requests, their declared lock sets, the stored procedures
pub(crate) mod replica; // run the log with a random thread schedule, crash and replay
pub(crate) mod sequencer; // cut requests into epochs, and run the serial oracle

pub use procedures::{Db, Outcome, Request, execute, initial_db};

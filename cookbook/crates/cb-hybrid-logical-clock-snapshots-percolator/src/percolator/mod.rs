//! PERCOLATOR: client-driven snapshot isolation on a store that has only single-row atomicity. There is no
//! coordinator: the commit of the primary row is the commit point, and recovery is lazy.

pub(crate) mod client; // the client state machine, one RPC per step
pub(crate) mod oracle; // the post-hoc checker of a whole run
pub(crate) mod sim; // random schedules with crashes and pauses, and recovery
pub(crate) mod store; // rows, locks, WRITE records, the timestamp oracle, resolve

pub use oracle::verify_percolator;
pub use sim::{PRun, run_percolator};
pub use store::{Bug, Lock, Store};

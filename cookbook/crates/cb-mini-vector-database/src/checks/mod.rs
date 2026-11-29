//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the binary runs them all, in the order
//! of the old single file. They print their report lines as they go, as the old file did, and panic with a message
//! that names the operation, filter or line when something is wrong.

mod blocks; // bitmaps, the filter printer and parser, recovery from every cut of the log
mod concurrency; // readers against a writer that compacts
mod large; // recall and plans on a larger collection; snapshot round trips and hostile snapshots
mod model; // the model test against a brute-force oracle
mod session; // the scripted protocol session and mangled lines
mod support; // test schemas, random metadata and filters, the logical content of a database

pub use blocks::{test_bitmap, test_filter_language, test_wal_cuts};
pub use concurrency::stress_pass;
pub use large::{large_collection, test_hostile_snapshots};
pub use model::model_tests;
pub use session::scripted_session;

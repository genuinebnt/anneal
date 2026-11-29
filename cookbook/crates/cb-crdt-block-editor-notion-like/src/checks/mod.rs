//! The checks, one function per section of the report. `cargo test` runs each one as a test (`tests/checks.rs`), and
//! the binary runs them all in the old order and prints what they return. Each panics with a message that names the
//! scenario or the seed when something is wrong.

mod convergence; // 2000 random schedules: the tree stays sound and every replica ends up the same
mod marks; // the Peritext essay's examples
mod net; // the simulated network and the random editor
mod session; // the scripted three-person session
mod structure; // moves, undo and redo, split and merge

pub use convergence::convergence;
pub use marks::peritext_scenarios;
pub use session::session;
pub use structure::{move_scenarios, split_merge_scenarios, undo_scenario};

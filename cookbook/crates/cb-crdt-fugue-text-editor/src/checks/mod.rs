//! The checks, one function per section of the report. `cargo test` runs each one as a test (`tests/checks.rs`), and
//! the binary runs them all in the old order and prints what they return. Each panics with a message that names the
//! engine and the seed when something is wrong.

mod cursors; // anchors, stickiness, selections
mod editing; // undo and redo, the diff adapter
mod random; // random schedules, convergence and the interleaving experiment
mod treap; // the treap against a Vec, and no full-document walks
mod wire; // bytes per character on the wire

pub use cursors::cursor_stability;
pub use editing::{diff_adapter, undo_redo};
pub use random::{fugue_convergence, interleaving, yata_convergence};
pub use treap::{local_edits_do_not_scan, treap_vs_vec_oracle};
pub use wire::overhead_report;

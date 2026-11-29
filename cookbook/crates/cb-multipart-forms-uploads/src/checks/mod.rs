//! The checks, in the order the demo runs them: eight sections over one loopback server ([`World`]), each printing
//! its transcript. Section 3 needs no network: it feeds one body to the parser in many chunk sizes. Each check panics
//! on its first failed assert. `cargo test` runs them (`tests/checks.rs`), and the binary runs them in order.

mod forms; // 1: urlencoded, against axum's Form
mod hostile; // 6, 7, 8: filenames, sniffing, malformed bodies
mod parsing; // 2 and 3: the bytes and the parse, chunking does not matter
mod streaming; // 4 and 5: 6 MB with bounded memory, 413 with no file left
mod world; // the server, its upload folder and the client

pub use forms::urlencoded_forms;
pub use hostile::{hostile_filenames, malformed_multipart, sniffing};
pub use parsing::{chunking_invariant, multipart_upload};
pub use streaming::{size_limit, streaming_upload};
pub use world::World;

//! The checks, one module per numbered section of the report. `cargo test` runs each one as a test
//! (`tests/checks.rs`), and the demo binary runs them all in order. Each returns the line the report prints, and panics
//! with a message that names the case when something is wrong.

mod compat; // 3. schema evolution
mod grpc; // 4. gRPC framing and 5. streaming
mod official; // 1. the official encoding examples
mod random; // 2. random messages, the merge law, fuzzing

pub use compat::compatibility;
pub use grpc::{framing_test, streaming_test};
pub use official::official_vectors;
pub use random::random_and_fuzz;

//! The checks, one function per part of the report, in the order the binary prints them. `cargo test` runs each one
//! as a test (`tests/checks.rs`). Each seeds its own generator, returns the text it reports, and panics with a message
//! that names the program, the seed or the nest when something is wrong.

mod demos; // directed demos: LICM safety, a conditional check, the pipeline on one loop
mod dominators; // dominators against the set definition
mod generate; // the seeded generator, random programs, inputs and nests
mod nests; // Part 3: the GCD test, interchange, fusion, locality
mod passes; // every pass on 1500 random programs

pub use demos::{demo_conditional_check, demo_licm_shapes, demo_strength};
pub use dominators::verify_dominators;
pub use nests::verify_nests;
pub use passes::verify_passes;

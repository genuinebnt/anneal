//! The checks, one function per section of the report. `cargo test` runs each one as a test (`tests/checks.rs`), and
//! the binary runs them all on one seeded generator, in the old order, and prints what they return. Each panics with
//! a message that names the domain, the site or the constraint set when something is wrong.

mod galois; // section 1: the Galois connection, local soundness, the fuel regression
mod generate; // the seeded generator, random programs and their concrete runs
mod random; // section 5: soundness on 2000 random programs
mod widening; // sections 2 and 3: widening and narrowing, the hand-written programs
mod zones; // section 4: difference-bound matrices

pub use galois::{fuel_regression, galois, local_soundness};
pub use generate::Rng;
pub use random::{RandomReport, random_programs};
pub use widening::{TableRow, domain_table, widening};
pub use zones::{zones, zones_closure};

/// The seed the report uses.
pub const SEED: u64 = 0xAB57_2AC7_0002_0821;

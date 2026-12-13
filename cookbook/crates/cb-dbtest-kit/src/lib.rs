//! RECIPE 4200 (database testing): the kit. Six small tools that every later recipe in "Testing database code" uses.
//! LEVEL: intermediate
//! Use in: writing a model-based, differential, crash or fuzz test for your own storage engine, index or transaction manager.
//!
//! WHAT: a test that proves a database works has four parts: something to GENERATE inputs, something that says what the
//! right ANSWER is (an oracle or a model), something that CHECKS the structure after every step (an invariant), and
//! something that SHRINKS a failure to a few lines you can read. The kit gives you each part in under 100 lines, so you
//! can see there is no magic in `proptest` or in the test suites of real engines.
//!
//! HOW: `Rng` is a seeded xorshift (a failing seed is the whole bug report). `ddmin` is Zeller's delta-debugging
//! algorithm: it removes chunks of a failing input while the failure stays. `run_model` generates operation
//! sequences, runs the system under test and the model side by side, and on a mismatch hands the sequence to `ddmin`.
//! `faults` holds the cheap ways to break bytes and I/O (flip a bit, tear a write, fail after N bytes). `invariant`
//! has the checks that are the same everywhere (sorted, no duplicates, sums conserved).
//!
//! VERIFIED: tests plant a bug in a toy map and check that `run_model` finds it and shrinks it to the 2-operation core.
//!
//! Read: https://www.st.cs.uni-saarland.de/papers/tse2002/ (Zeller and Hildebrandt, "Simplifying and Isolating
//! Failure-Inducing Input") and https://www.cs.tufts.edu/~nr/cs257/archive/john-hughes/quick.pdf (Claessen and Hughes, QuickCheck)

pub mod ddmin;
pub mod faults;
pub mod invariant;
pub mod model;
pub mod rng;

pub use ddmin::ddmin;
pub use model::{Failure, Op, run_model};
pub use rng::Rng;

//! Data both the binary and the tests use: the synthetic capture, the seeded generator and the mutator.

mod scenario;

pub(crate) use scenario::{A4, B4, MAC_A, MAC_B, mutate, tcp4};
pub use scenario::{Rng, scenario};

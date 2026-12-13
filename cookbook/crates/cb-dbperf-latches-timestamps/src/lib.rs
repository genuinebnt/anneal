//! Four small concurrency experiments, each with an oracle test, and a litmus run of the optimistic read protocol.

pub mod index;
pub mod litmus;
pub mod locktable;
pub mod timestamps;
pub mod versions;

/// Pads a value to its own 128-byte block so two neighbours never share a cache line (or an adjacent-line prefetch pair).
#[repr(align(128))]
#[derive(Default)]
pub struct Padded<T>(pub T);

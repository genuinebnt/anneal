//! The checks: the property tests that justify each design choice. `cargo test` runs each one as a test
//! (`tests/checks.rs`), and [`run`] runs them all in the old file's order for the binary. Each check returns the lines
//! it reports and panics with a message that says what broke.

mod decimal; // random triples, parse and display, overflow and mismatch errors
mod formatting; // fixed cases and a random format/parse round trip
mod ledger; // random postings with injected failures
mod pitfalls; // where to round, and where f64 goes wrong
mod rounding; // div_round exhaustively, tie bias, allocation

pub use decimal::check_decimal;
pub use formatting::check_formatting;
pub use ledger::check_ledger;
pub use pitfalls::check_pitfalls;
pub use rounding::{check_allocation, exhaustive_rounding, tie_bias};

/// The seed of the one generator the binary threads through the random checks, in order: allocation, decimal,
/// pitfalls, formatting, ledger.
pub const SEED: u64 = 0x9E37_79B9_7F4A_7C15;

/// A xorshift64 generator: seeded, so every run draws the same cases.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % (hi - lo + 1) as u64) as i64
    }
}

/// Runs every check in the old file's order, one generator through all of them, and hands each line to `out` as
/// soon as its check has passed.
pub fn run(out: &mut dyn FnMut(&str)) {
    let mut rng = Rng::new(SEED);
    let mut show = |lines: Vec<String>| lines.iter().for_each(|l| out(l));
    show(exhaustive_rounding());
    show(tie_bias());
    show(check_allocation(&mut rng));
    show(check_decimal(&mut rng));
    show(check_pitfalls(&mut rng));
    show(check_formatting(&mut rng));
    show(check_ledger(&mut rng));
}

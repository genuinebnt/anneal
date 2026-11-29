//! The checks, one module per section of the old report. `cargo test` runs each one as a test (`tests/checks.rs`), and
//! [`run`] runs them all in the report's order for the binary. Each check returns the lines it reports and panics with
//! a message that says what broke.

mod compensated; // 5. fma and 6. summation
mod layouts; // 1. hand decoding against the hardware
mod pitfalls; // 7. comparison pitfalls and 8. round-trip printing
mod reference; // the table reference soft float is checked against
mod soft; // 2. the exhaustive minifloat and random binary16
mod ulps; // 3. ulps and nextafter, 4. cancellation

pub use compensated::{fma_study, summation_study};
pub use layouts::check_layouts;
pub use pitfalls::{comparison_pitfalls, roundtrip};
pub use soft::{exhaustive_minifloat, random_binary16};
pub use ulps::{cancellation, check_ulps};

use std::sync::Mutex;

/// The seed of the one generator the binary threads through the random checks, in order: layouts, binary16, ulps,
/// fma, summation, round trip.
pub const SEED: u64 = 0x2545F4914F6CDD1D;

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
    /// uniform in [-1, 1)
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 52) as f64 - 1.0
    }
}

/// Held for the whole swap of the panic hook. The hook is global to the process and tests run in parallel: without
/// the lock, two swaps could interleave and one would restore the other's silent hook for good.
static HOOK_LOCK: Mutex<()> = Mutex::new(());

/// Did `f` panic? (silently: these are the expected refusals)
fn panics(f: impl FnOnce() + std::panic::UnwindSafe) -> bool {
    let _swap = HOOK_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(f);
    std::panic::set_hook(hook);
    r.is_err()
}

/// Runs every check in the report's order, one generator through all of them, and hands each line to `out` as soon
/// as its check has passed.
pub fn run(out: &mut dyn FnMut(&str)) {
    let mut rng = Rng::new(SEED);
    let mut show = |lines: Vec<String>| lines.iter().for_each(|l| out(l));
    show(check_layouts(&mut rng));
    show(exhaustive_minifloat());
    show(random_binary16(&mut rng));
    show(check_ulps(&mut rng));
    show(cancellation());
    show(fma_study(&mut rng));
    show(summation_study(&mut rng));
    show(comparison_pitfalls());
    show(roundtrip(&mut rng));
}

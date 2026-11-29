//! The seeded generator and random closed terms. Few names on purpose, so shadowing and capture happen all the time.

use crate::named::{T, app, lam, var};

// ------------------------------------------------------------------ rng
/// A xorshift generator: small, fast and the same on every machine, so every run draws the same terms.
pub struct Rng(u64);
impl Rng {
    /// A generator that starts at `seed` (which must not be 0: xorshift stays at 0 forever).
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

// ------------------------------------------------------------------ random terms
fn gen_term(r: &mut Rng, d: usize, scope: &mut Vec<&'static str>) -> T {
    const NAMES: [&str; 3] = ["x", "y", "z"]; // few names on purpose: shadowing and capture happen all the time
    if d == 0 {
        return if scope.is_empty() {
            lam("x", var("x"))
        } else {
            var(scope[r.below(scope.len())])
        };
    }
    match r.below(10) {
        0..=2 if !scope.is_empty() => var(scope[r.below(scope.len())]),
        3..=5 => {
            let n = NAMES[r.below(3)];
            scope.push(n);
            let b = gen_term(r, d - 1, scope);
            scope.pop();
            lam(n, b)
        }
        _ => app(gen_term(r, d - 1, scope), gen_term(r, d - 1, scope)),
    }
}
pub(crate) fn random_closed(r: &mut Rng, d: usize) -> T {
    gen_term(r, d, &mut vec![])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::named::fv;

    #[test]
    fn the_same_seed_draws_the_same_terms() {
        let (mut a, mut b) = (Rng::new(42), Rng::new(42));
        for _ in 0..50 {
            assert_eq!(random_closed(&mut a, 5), random_closed(&mut b, 5));
        }
    }

    #[test]
    fn random_terms_are_closed() {
        let mut r = Rng::new(7);
        for _ in 0..200 {
            assert!(fv(&random_closed(&mut r, 6)).is_empty());
        }
    }
}

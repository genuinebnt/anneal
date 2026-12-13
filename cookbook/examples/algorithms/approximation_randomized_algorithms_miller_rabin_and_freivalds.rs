//! RECIPE 6053 (algorithms): Monte Carlo checks with measured error: Miller-Rabin primality and Freivalds' matrix-product check.
//! LEVEL: advanced
//! Use in: primality testing, randomised verification of a result that is expensive to recompute.   Run: cargo run --release --example approximation_randomized_algorithms_miller_rabin_and_freivalds
//! COMMON USES: cryptographic prime generation (Miller-Rabin), verifying big matrix products or pipelines cheaply (Freivalds-style fingerprints).
#![allow(dead_code)]
//!
//! PART 2, randomised algorithms, continued (Monte Carlo: random answer, bounded error). Sections 10 and 11 of the
//! approximation set:
//!   - Miller-Rabin: for an odd composite at most 1/4 of the bases are strong liars; we count the liars exactly for every odd
//!     composite below 5000, then compare the deterministic 12-base test with a sieve.
//!   - Freivalds: checking A*B == C in O(n^2) per round with a random 0/1 vector; a wrong C is missed with probability <= 1/2 per round
//!     (we measure exactly 1/2 for a single-entry error) and 2^-k after k rounds.
//!
//! THE SET: the approximation and randomised sections are split by topic, one file each. Sections keep their numbers, so
//! "section 3" means that section, in whichever file holds it:
//!   approximation_randomized_algorithms                             1 vertex cover, 2 set cover
//!   approximation_randomized_algorithms_metric_tsp                  3 metric TSP: MST doubling and Christofides-lite
//!   approximation_randomized_algorithms_cuts_centers_and_packing    4 max-cut, 5 k-center, 6 knapsack FPTAS, 7 LPT
//!   approximation_randomized_algorithms_karger_and_quicksort        8 Karger min cut, 9 randomised quicksort and quickselect
//!   approximation_randomized_algorithms_miller_rabin_and_freivalds  10 Miller-Rabin, 11 Freivalds
//! The lead file explains what a rho-approximation is; part 2 (sections 8 to 11) opens in the Karger file, which explains
//! Las Vegas and Monte Carlo.
//!
//! Read: https://en.wikipedia.org/wiki/Miller%E2%80%93Rabin_primality_test ; https://en.wikipedia.org/wiki/Freivalds%27_algorithm
//!
//! TRY NEXT:
//!   - [S] Lower `Freivalds` rounds from 30 to 1 in `freivalds_demo` and count how many of the 1500 wrong products slip through;
//!     predict the number first from the 1/2 per-round miss rate.

// ---------------------------------------------------------------------------------------------------------------------
// Seeded randomness.
// ---------------------------------------------------------------------------------------------------------------------
struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// 10. Miller-Rabin.
// ---------------------------------------------------------------------------------------------------------------------
fn mulmod(a: u64, b: u64, m: u64) -> u64 {
    (a as u128 * b as u128 % m as u128) as u64
}
fn powmod(mut b: u64, mut e: u64, m: u64) -> u64 {
    let mut r = 1 % m;
    b %= m;
    while e > 0 {
        if e & 1 == 1 {
            r = mulmod(r, b, m);
        }
        b = mulmod(b, b, m);
        e >>= 1;
    }
    r
}

/// true = "n passes base a" (n is a strong probable prime to base a); false = a PROVES n composite.
fn passes_base(n: u64, a: u64) -> bool {
    let (mut d, mut s) = (n - 1, 0);
    while d % 2 == 0 {
        d /= 2;
        s += 1;
    }
    let mut x = powmod(a, d, n);
    if x == 1 || x == n - 1 {
        return true;
    }
    for _ in 1..s {
        x = mulmod(x, x, n);
        if x == n - 1 {
            return true;
        }
    }
    false
}

/// Deterministic for all u64: the first 12 primes as bases are a proven sufficient set.
fn is_prime(n: u64) -> bool {
    const BASES: [u64; 12] = [2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37];
    if n < 2 {
        return false;
    }
    for &p in &BASES {
        if n.is_multiple_of(p) {
            return n == p;
        }
    }
    BASES.iter().all(|&a| passes_base(n, a))
}

fn miller_rabin_demo() {
    // Exhaustive liar census for odd composites: at most 1/4 of the bases lie.
    let mut worst = (0f64, 0u64);
    for n in (9u64..5000).step_by(2).filter(|&n| !is_prime(n)) {
        let liars = (2..n - 1).filter(|&a| passes_base(n, a)).count();
        let frac = liars as f64 / (n - 3) as f64;
        assert!(frac <= 0.25 + 1e-12, "n={n}: liar fraction {frac}");
        if frac > worst.0 {
            worst = (frac, n);
        }
    }
    println!(
        "miller-rabin: worst liar fraction among odd composites < 5000 is {:.3} at n={} (theory: <= 0.25)",
        worst.0, worst.1
    );

    // Deterministic test vs sieve.
    let limit = 200_000usize;
    let mut sieve = vec![true; limit];
    sieve[0] = false;
    sieve[1] = false;
    for i in 2..limit {
        if sieve[i] {
            for j in (i * i..limit).step_by(i) {
                sieve[j] = false;
            }
        }
    }
    assert!((0..limit).all(|i| is_prime(i as u64) == sieve[i]));
    assert!(is_prime((1u64 << 61) - 1));
    assert!(
        !is_prime(561),
        "Carmichael number fools the Fermat test but not Miller-Rabin"
    );
    assert!(
        !is_prime(3_215_031_751),
        "strong pseudoprime to bases 2,3,5,7 is caught by the 12-base set"
    );
    assert!(!is_prime(((1u64 << 31) - 1) * ((1u64 << 31) - 1)));

    // Randomised error: n = 2047 is a strong liar for base 2. Measure the miss rate of 2 random bases.
    let n = 2047u64;
    let liars = (2..n - 1).filter(|&a| passes_base(n, a)).count() as f64 / (n - 3) as f64;
    let mut rng = Rng::new(10);
    let trials = 40_000;
    let miss = (0..trials)
        .filter(|_| (0..2).all(|_| passes_base(n, 2 + rng.below((n - 3) as usize) as u64)))
        .count() as f64
        / trials as f64;
    let expect = liars * liars;
    let sigma = (expect * (1.0 - expect) / trials as f64).sqrt();
    assert!(
        (miss - expect).abs() < 5.0 * sigma + 1e-4,
        "miss {miss} vs {expect}"
    );
    println!(
        "miller-rabin n=2047: liar fraction {liars:.4}; two random bases miss it {miss:.5} (expected {expect:.5})"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// 11. Freivalds' algorithm.
// ---------------------------------------------------------------------------------------------------------------------
type Mat = Vec<Vec<i64>>;
fn matmul(a: &Mat, b: &Mat) -> Mat {
    let n = a.len();
    (0..n)
        .map(|i| {
            (0..n)
                .map(|j| (0..n).map(|k| a[i][k] * b[k][j]).sum())
                .collect()
        })
        .collect()
}
fn matvec(a: &Mat, v: &[i64]) -> Vec<i64> {
    a.iter()
        .map(|row| row.iter().zip(v).map(|(x, y)| x * y).sum())
        .collect()
}
/// One Freivalds round: compare A(Br) with Cr in O(n^2). `true` = "looks equal".
fn freivalds_round(a: &Mat, b: &Mat, c: &Mat, rng: &mut Rng) -> bool {
    let r: Vec<i64> = (0..a.len()).map(|_| rng.below(2) as i64).collect();
    matvec(a, &matvec(b, &r)) == matvec(c, &r)
}

fn freivalds_demo() {
    let mut rng = Rng::new(11);
    let rand_mat = |rng: &mut Rng, n: usize| -> Mat {
        (0..n)
            .map(|_| (0..n).map(|_| rng.below(10) as i64).collect())
            .collect()
    };
    // Correct products are never rejected (one-sided error).
    for _ in 0..1000 {
        let n = 1 + rng.below(8);
        let (a, b) = (rand_mat(&mut rng, n), rand_mat(&mut rng, n));
        let c = matmul(&a, &b);
        assert!(freivalds_round(&a, &b, &c, &mut rng));
    }
    // A product wrong in a single entry: per-round miss probability is exactly 1/2 for 0/1 vectors.
    let n = 6;
    let (a, b) = (rand_mat(&mut rng, n), rand_mat(&mut rng, n));
    let mut c = matmul(&a, &b);
    c[2][3] += 1;
    let trials = 20_000;
    let miss = (0..trials)
        .filter(|_| freivalds_round(&a, &b, &c, &mut rng))
        .count() as f64
        / trials as f64;
    let sigma = (0.25 / trials as f64).sqrt();
    assert!(
        (miss - 0.5).abs() < 5.0 * sigma,
        "per-round miss rate {miss}"
    );
    // 30 rounds: every one of 1500 wrong products is caught (miss probability 2^-30 each).
    for _ in 0..1500 {
        let n = 2 + rng.below(7);
        let (a, b) = (rand_mat(&mut rng, n), rand_mat(&mut rng, n));
        let mut c = matmul(&a, &b);
        let (i, j) = (rng.below(n), rng.below(n));
        c[i][j] += 1 + rng.below(5) as i64;
        assert!(
            !(0..30).all(|_| freivalds_round(&a, &b, &c, &mut rng)),
            "wrong product accepted"
        );
    }
    println!(
        "freivalds: per-round miss rate {miss:.3} (expect 0.5); 30 rounds caught all 1500 wrong products"
    );
}

fn main() {
    miller_rabin_demo();
    freivalds_demo();
    println!("all approximation ratios and probabilities verified");
}

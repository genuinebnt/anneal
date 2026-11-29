//! The checks, one function per section. Each takes the shared seeded [`Rng`], returns the report lines the binary
//! prints, and panics with a message that names the case when something is wrong. The demo binary runs them in order
//! on one generator; `cargo test` runs each on its own (`tests/checks.rs`).

use std::fmt::Write as _;

use crate::parser::parse_pair;
use crate::prolog::{run_query, sol_strings};
use crate::terms::show;
use crate::unify::{mgu_robinson, mgu_uf};

mod datalog;
mod kanren;
mod prolog;
mod rewriting;
mod unification;

/// The seeded xorshift generator every randomised check draws from. The binary passes one generator through all five
/// sections in order, so its numbers depend on that order.
pub struct Rng(u64);
impl Rng {
    /// A generator that starts from `seed` (which must not be 0).
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
}

/// Section 1: four worked pairs, the occurs check, the exponential family and the random agreement check.
pub fn unification(rng: &mut Rng) -> String {
    let mut out = String::new();
    let cases = [
        ("f(X,g(Y))", "f(a,Z)", true),
        ("f(X,X)", "f(a,b)", false),
        ("X", "f(X)", false),
        ("g(X,f(X))", "g(f(Y),Z)", true),
    ];
    for (a, b, unifiable) in cases {
        let (ta, tb) = parse_pair(a, b);
        let r = mgu_uf(&ta, &tb);
        assert_eq!(r.is_some(), unifiable, "{a} =? {b}");
        writeln!(
            out,
            "  {a} =? {b}  ->  {}",
            match &r {
                Some(s) => {
                    let mut v: Vec<String> = s
                        .iter()
                        .map(|(k, t)| format!("_{k}:={}", show(t)))
                        .collect();
                    v.sort();
                    v.join(", ")
                }
                None => "no unifier".into(),
            }
        )
        .unwrap();
    }
    let (x, fx) = parse_pair("X", "f(X)");
    assert!(mgu_robinson(&x, &fx).is_none(), "occurs check");
    out += &unification::exponential_family();
    out += &unification::check_unification(rng);
    out
}

/// Section 2: Knuth-Bendix completion of the group axioms, checked in S3.
pub fn rewriting(rng: &mut Rng) -> String {
    rewriting::check_group_completion(rng)
}

/// Section 3: two sample queries, then the engine against brute-force oracles.
pub fn prolog(rng: &mut Rng) -> String {
    let mut out = String::new();
    let r = run_query(prolog::LISTS, "append(X,Y,[1,2]).", 10);
    writeln!(out, "  append(X,Y,[1,2]): {}", sol_strings(&r).join(" | ")).unwrap();
    let r = run_query(prolog::LISTS, "max(3,9,Z), perm([a,b,c],P).", 3);
    writeln!(
        out,
        "  max(3,9,Z), perm([a,b,c],P) first 3: {}",
        sol_strings(&r).join(" | ")
    )
    .unwrap();
    out += &prolog::check_prolog(rng);
    out
}

/// Section 4: miniKanren relations forwards and backwards, cross-checked with Prolog, and synthesis.
pub fn kanren(rng: &mut Rng) -> String {
    kanren::kanren_section(rng)
}

/// Section 5: Datalog against Floyd-Warshall, naive against semi-naive, and the cycle SLD cannot finish.
pub fn datalog(rng: &mut Rng) -> String {
    datalog::check_datalog(rng)
}

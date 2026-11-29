//! The attack on [`crate::redos`]: `(a*)*!` against a run of `a`s. First, 4000 random patterns show that both
//! matchers agree whenever the backtracker finishes.

use crate::redos::*;
use crate::rng::Rng;
fn random_re(r: &mut Rng, depth: u32) -> Re {
    match r.below(if depth >= 3 { 1 } else { 4 }) {
        0 => Re::Char(b'a' + r.below(2) as u8),
        1 => seq(random_re(r, depth + 1), random_re(r, depth + 1)),
        2 => alt(random_re(r, depth + 1), random_re(r, depth + 1)),
        _ => star(random_re(r, depth + 1)),
    }
}
pub fn redos() {
    let mut r = Rng::new(8);
    let mut compared = 0;
    for _ in 0..4000 {
        let re = random_re(&mut r, 0);
        let s: Vec<u8> = (0..r.below(8)).map(|_| b'a' + r.below(2) as u8).collect();
        if let (Some(b), _) = backtrack_match(&re, &s) {
            assert_eq!(b, nfa_match(&re, &s).0, "{re:?} on {s:?}");
            compared += 1;
        }
    }
    assert!(compared > 3500, "{compared}");
    let evil = seq(star(star(Re::Char(b'a'))), Re::Char(b'!')); // (a*)*!
    let attack = |n: usize| vec![b'a'; n];
    let (b10, b14, b30) = (
        backtrack_match(&evil, &attack(10)).1,
        backtrack_match(&evil, &attack(14)).1,
        backtrack_match(&evil, &attack(30)).0,
    );
    assert!(
        b14 > 12 * b10,
        "attack: four more bytes multiply the work: {b10} -> {b14}"
    );
    assert_eq!(
        b30, None,
        "attack: 30 bytes exhaust a 3 million step budget"
    );
    let (n1, n2) = (
        nfa_match(&evil, &attack(1000)).1,
        nfa_match(&evil, &attack(2000)).1,
    );
    assert!(n2 <= n1 * 2 + 10, "the automaton is linear: {n1} -> {n2}");
    assert!(!nfa_match(&evil, &attack(2000)).0);
    println!(
        "      backtracking steps: n=10 {b10}, n=14 {b14}, n=30 gave up at 3000000; NFA n=1000 {n1}, n=2000 {n2}"
    );
}

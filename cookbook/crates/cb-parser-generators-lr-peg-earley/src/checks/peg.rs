//! PEG: packrat against naive backtracking on an adversarial grammar, linear steps on arithmetic, left recursion
//! detected, and lookahead recognising a^n b^n c^n.

use crate::checks::corpus::oracle_anbncn;
use crate::peg::{peg_anbncn, peg_arith, peg_arith_left_recursive, peg_chain, peg_run};

/// Packrat against naive backtracking, linear steps on arithmetic, and left recursion detected.
pub fn peg_packrat() {
    println!(
        "\nPEG R_i <- R_(i+1) 'a' / R_(i+1) 'b' on input z b^n (adversarial for backtracking):"
    );
    println!(
        "  {:>3} {:>12} {:>12} {:>10}",
        "n", "naive steps", "packrat", "memo hits"
    );
    for n in [8usize, 12, 16, 20] {
        let g = peg_chain(n);
        let input = format!("z{}", "b".repeat(n));
        let (naive, memo) = (peg_run(&g, &input, false), peg_run(&g, &input, true));
        println!(
            "  {n:>3} {:>12} {:>12} {:>10}",
            naive.steps, memo.steps, memo.hits
        );
        assert_eq!(naive.accepted, Ok(true));
        assert_eq!(memo.accepted, Ok(true));
        assert!(
            naive.steps >= 1 << n,
            "naive backtracking is exponential: 2^{n}"
        );
        assert!(memo.steps <= 12 * n as u64 + 12, "packrat is linear");
        assert!(memo.hits as usize >= n);
    }
    println!("\nPEG arithmetic E <- T ('+' T)*: steps grow linearly with input length");
    let pa = peg_arith();
    let mut prev = 0u64;
    for reps in [100usize, 1000, 10000] {
        let s = format!("n{}", "+n*(n+n)".repeat(reps));
        let r = peg_run(&pa, &s, true);
        assert_eq!(r.accepted, Ok(true));
        println!(
            "  len={:<7} steps={:<8} steps/char={:.2}",
            s.len(),
            r.steps,
            r.steps as f64 / s.len() as f64
        );
        assert!(r.steps <= 12 * s.len() as u64);
        if prev > 0 {
            assert!((r.steps as f64 / prev as f64) < 11.0);
        }
        prev = r.steps;
    }
    let lr_text = peg_run(&peg_arith_left_recursive(), "n+n", true).accepted;
    println!(
        "\nleft recursion E <- E '+' T / T:  {}",
        lr_text.as_ref().unwrap_err()
    );
    assert!(lr_text.is_err());
    assert_eq!(
        peg_run(&peg_arith(), "n+n", true).accepted,
        Ok(true),
        "the rewrite works"
    );
}

/// Lookahead gives PEG more than context-free power: a^n b^n c^n.
pub fn peg_lookahead() {
    let g = peg_anbncn();
    let mut checked = 0;
    for len in 0..=9u32 {
        for code in 0..3u32.pow(len) {
            let s: String = (0..len)
                .map(|i| ['a', 'b', 'c'][((code / 3u32.pow(i)) % 3) as usize])
                .collect();
            assert_eq!(
                peg_run(&g, &s, true).accepted,
                Ok(oracle_anbncn(&s)),
                "a^n b^n c^n on {s:?}"
            );
            checked += 1;
        }
    }
    println!(
        "PEG with &-lookahead recognises a^n b^n c^n: all {checked} strings over {{a,b,c}} up to length 9 agree with the oracle"
    );
}

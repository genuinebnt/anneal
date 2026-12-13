//! Earley on ambiguous grammars: Catalan tree counts, every tree of a short input, and how the work grows
//! (cubic when ambiguous, near linear when not).

use crate::checks::corpus;
use crate::checks::corpus::catalan;
use crate::earley::{all_trees, count_trees, earley};

/// Earley counts and enumerates the trees of ambiguous grammars.
pub fn earley_ambiguity() {
    let ambig = corpus::ambig();
    let dangling = corpus::dangling();

    println!("\nEarley on S->SS|a: parse trees of a^n = Catalan(n-1)");
    print!("  n:      ");
    (1..=12).for_each(|n| print!("{n:>6}"));
    print!("\n  trees:  ");
    for n in 1..=12 {
        let input: Vec<char> = "a".repeat(n).chars().collect();
        let chart = earley(&ambig, &input);
        let cnt = count_trees(&ambig, &input, &chart);
        assert!(chart.accepted);
        assert_eq!(cnt, catalan(n as u32 - 1), "a^{n}");
        print!("{cnt:>6}");
    }
    println!();
    let big: Vec<char> = "a".repeat(18).chars().collect();
    let cnt = count_trees(&ambig, &big, &earley(&ambig, &big));
    assert_eq!(cnt, 129644790); // Catalan(17)
    println!("  n=18: {cnt} trees counted without enumerating them");
    let input: Vec<char> = "aaaa".chars().collect();
    let chart = earley(&ambig, &input);
    let trees = all_trees(&ambig, &input, &chart.done, 0, 0, 4);
    assert_eq!(trees.len(), 5);
    println!(
        "  all 5 trees of aaaa: {}",
        trees
            .iter()
            .map(|t| t.show(&ambig))
            .collect::<Vec<_>>()
            .join("  ")
    );
    let input: Vec<char> = "iiaea".chars().collect();
    let chart = earley(&dangling, &input);
    let trees = all_trees(&dangling, &input, &chart.done, 0, 0, 5);
    assert_eq!(trees.len(), 2);
    println!("  dangling else, iiaea has {} parses:", trees.len());
    trees
        .iter()
        .for_each(|t| println!("    {}", t.show(&dangling)));
    assert!(
        trees
            .iter()
            .any(|t| t.show(&dangling) == "(S i (S i (S a) e (S a)))"),
        "the LR default-shift parse is one of them"
    );
}

/// Cubic growth for an ambiguous grammar, near linear for an LR-friendly one.
pub fn earley_work() {
    let ambig = corpus::ambig();
    let arith = corpus::arith();

    println!("\nEarley work (chart items processed + completer steps):");
    let mut prev = 0u64;
    for n in [20usize, 40, 80, 160] {
        let ops = earley(&ambig, &vec!['a'; n]).ops;
        let ratio = if prev > 0 {
            format!("x{:.1} per doubling", ops as f64 / prev as f64)
        } else {
            String::new()
        };
        println!("  S->SS|a   n={n:<4} ops={ops:<10} {ratio}");
        if prev > 0 {
            assert!(
                ops as f64 / prev as f64 > 5.0,
                "ambiguous grammar should be about cubic"
            );
        }
        prev = ops;
    }
    let mut prev = 0u64;
    for reps in [10usize, 20, 40, 80] {
        let s: Vec<char> = format!("n{}", "+n*n".repeat(reps)).chars().collect();
        let ops = earley(&arith, &s).ops;
        println!(
            "  arith     len={:<4} ops={ops:<10} {}",
            s.len(),
            if prev > 0 {
                format!("x{:.1} per doubling", ops as f64 / prev as f64)
            } else {
                String::new()
            }
        );
        if prev > 0 {
            assert!(
                (ops as f64 / prev as f64) < 3.0,
                "unambiguous LR-friendly input should be near linear"
            );
        }
        prev = ops;
    }
}

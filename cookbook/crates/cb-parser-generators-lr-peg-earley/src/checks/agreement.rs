//! All engines against the oracles on 2000 random strings, precedence against the stratified grammar, palindromes,
//! and the summary table computed from the same experiments.

use std::collections::HashMap;

use crate::checks::corpus::{oracle_arith, oracle_palindrome, oracle_parens, sample_strings};
use crate::checks::{Rng, corpus};
use crate::earley::{all_trees, count_trees, earley};
use crate::grammar::Grammar;
use crate::lr::{Assoc, Lr, Prec, build_slr, lr_parse};
use crate::peg::{PegGrammar, peg_arith, peg_palindrome, peg_parens, peg_run};

/// What the summary table and the last line need from `engines_agree`.
pub struct Agreement {
    /// random strings run on all three engines
    pub total: usize,
    /// palindromes the PEG rejected although they are in the language
    pub peg_missed: usize,
}

/// Every engine against the oracles on random strings, then palindromes.
pub fn engines_agree() -> Agreement {
    let arith = corpus::arith();
    let parens = corpus::parens();
    let palin = corpus::palin();
    let plain_expr = corpus::plain_expr();
    let lr_arith = build_slr(&arith, None);
    let lr_parens = build_slr(&parens, None);
    let lr_palin = build_slr(&palin, None);

    let mut rng = Rng(0x0DEC_0DED_5EED);
    let engines = |g: &Grammar, lr: &Lr, pg: &PegGrammar, s: &str| -> (bool, Option<bool>, bool) {
        let chars: Vec<char> = s.chars().collect();
        let e = earley(g, &chars).accepted;
        let l = if lr.conflicts.is_empty() {
            Some(lr_parse(lr, s).is_ok())
        } else {
            None
        };
        let p = peg_run(pg, s, true).accepted.unwrap();
        (e, l, p)
    };
    let mut total = 0;
    for (name, g, lr, pg, alphabet, oracle) in [
        (
            "balanced parens",
            &parens,
            &lr_parens,
            &peg_parens(),
            vec!['(', ')'],
            oracle_parens as fn(&str) -> bool,
        ),
        (
            "arithmetic",
            &arith,
            &lr_arith,
            &peg_arith(),
            vec!['n', '+', '*', '(', ')'],
            oracle_arith,
        ),
    ] {
        let strings = sample_strings(g, &alphabet, &mut rng, 1000);
        let (mut yes, mut tree_checks) = (0, 0);
        for s in &strings {
            let want = oracle(s);
            let (e, l, p) = engines(g, lr, pg, s);
            assert_eq!(
                (e, l, p),
                (want, Some(want), want),
                "{name}: engines disagree on {s:?}"
            );
            if want {
                yes += 1;
                if s.len() <= 24 {
                    // For an unambiguous grammar the single Earley tree must equal the LR parse tree.
                    let chars: Vec<char> = s.chars().collect();
                    let chart = earley(g, &chars);
                    let trees = all_trees(g, &chars, &chart.done, g.start, 0, chars.len());
                    assert_eq!(trees.len() as u128, count_trees(g, &chars, &chart));
                    assert_eq!(
                        trees,
                        vec![lr_parse(lr, s).unwrap()],
                        "{name}: LR and Earley trees differ on {s:?}"
                    );
                    tree_checks += 1;
                }
            }
        }
        total += strings.len();
        println!(
            "{name:<16}: PEG, SLR(1), Earley and the oracle agree on {} strings ({yes} members; {tree_checks} LR tree == Earley tree)",
            strings.len()
        );
    }
    // Precedence-resolved ambiguous grammar parses to the same operator tree as the stratified grammar.
    let lr_plain_prec = build_slr(
        &plain_expr,
        Some(&Prec(HashMap::from([
            ('+', (1, Assoc::Left)),
            ('*', (2, Assoc::Left)),
        ]))),
    );
    assert!(lr_plain_prec.conflicts.is_empty());
    let mut same = 0;
    for s in sample_strings(&arith, &['n', '+', '*', '(', ')'], &mut rng, 600) {
        if oracle_arith(&s) {
            assert_eq!(
                lr_parse(&lr_plain_prec, &s).unwrap().shape(),
                lr_parse(&lr_arith, &s).unwrap().shape(),
                "{s}"
            );
            same += 1;
        }
    }
    println!(
        "precedence-resolved E->E+E|E*E|... gives the same operator tree as the stratified grammar on {same} sentences"
    );
    assert!(total >= 2000 && same > 50);

    // Palindromes: Earley matches the oracle; PEG is sound but incomplete; SLR(1) cannot even build a table.
    let strings = sample_strings(&palin, &['a', 'b'], &mut rng, 600);
    let (mut members, mut peg_missed) = (0, 0);
    for s in &strings {
        let want = oracle_palindrome(s);
        let chars: Vec<char> = s.chars().collect();
        assert_eq!(earley(&palin, &chars).accepted, want, "palindrome {s:?}");
        let p = peg_run(&peg_palindrome(), s, true).accepted.unwrap();
        assert!(!p || want, "PEG accepted a non-palindrome {s:?}");
        members += want as usize;
        peg_missed += (want && !p) as usize;
    }
    assert!(
        peg_missed > 0,
        "ordered choice should miss some palindromes"
    );
    println!(
        "palindromes     : Earley agrees with the oracle on {} strings ({members} members); PEG missed {peg_missed} of them (ordered choice commits to `a`); SLR(1) has {} conflicts",
        strings.len(),
        lr_palin.conflicts.len()
    );
    assert_eq!(peg_run(&peg_palindrome(), "abba", true).accepted, Ok(false));
    assert!(oracle_palindrome("abba"));
    Agreement { total, peg_missed }
}

/// Which technique handles which grammar class: the table, computed from the same experiments.
pub fn summary(peg_missed: usize) {
    let arith = corpus::arith();
    let parens = corpus::parens();
    let palin = corpus::palin();
    let ambig = corpus::ambig();
    let dangling = corpus::dangling();
    let ambig_expr = corpus::ambig_expr();
    let prec_full = corpus::prec_full();
    let lr_arith = build_slr(&arith, None);
    let lr_parens = build_slr(&parens, None);
    let raw = build_slr(&ambig_expr, None);
    let lr_prec = build_slr(&ambig_expr, Some(&prec_full));
    let lr_dangling = build_slr(&dangling, None);
    let lr_palin = build_slr(&palin, None);
    let lr_ambig = build_slr(&ambig, None);

    println!("\nWhich technique handles which grammar class (measured above):");
    println!(
        "  {:<34} {:<32} {:<32} {:<12}",
        "grammar", "PEG / packrat", "SLR(1) tables", "Earley"
    );
    let rows: Vec<(&str, String, String, String)> = vec![
        (
            "balanced parens",
            "ok".into(),
            format!("ok ({} states)", lr_parens.action.len()),
            "ok".into(),
        ),
        (
            "arithmetic, left-recursive CFG",
            "loops; needs rewrite to (..)*".into(),
            format!("ok ({} states)", lr_arith.action.len()),
            "ok".into(),
        ),
        (
            "ambiguous E->E+E|... + precedence",
            "n/a (use precedence climbing)".into(),
            format!(
                "{} conflicts, {} resolved",
                raw.conflicts.len(),
                lr_prec.resolved_by_precedence
            ),
            "all trees".into(),
        ),
        (
            "ambiguous S->SS|a",
            "left recursive, not expressible".into(),
            format!("{} conflicts", lr_ambig.conflicts.len()),
            "Catalan counts".into(),
        ),
        (
            "dangling else",
            "first match wins silently".into(),
            format!(
                "{} S/R conflict (shift default)",
                lr_dangling.conflicts.len()
            ),
            "both parses".into(),
        ),
        (
            "palindromes",
            format!("subset only ({peg_missed} misses)"),
            format!("{} conflicts", lr_palin.conflicts.len()),
            "ok".into(),
        ),
        (
            "a^n b^n c^n (not context-free)",
            "ok via lookahead".into(),
            "impossible".into(),
            "impossible".into(),
        ),
    ];
    for (g, p, l, e) in rows {
        println!("  {g:<34} {p:<26} {l:<22} {e:<12}");
    }
}

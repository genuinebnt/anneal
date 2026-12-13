//! The public API, used the way a reader would: one grammar notation, three engines.

use parser_generators_lr_peg_earley::{
    Assoc, Grammar, Prec, build_slr, count_trees, earley, lr_parse, peg_anbncn, peg_arith,
    peg_parens, peg_run,
};

#[test]
fn the_three_engines_accept_the_same_arithmetic() {
    let g = Grammar::parse("E->E+T|T;T->T*F|F;F->(E)|n");
    let lr = build_slr(&g, None);
    assert_eq!(lr.conflict_count(), 0);
    for (s, ok) in [
        ("n+n*n", true),
        ("(n+n)*n", true),
        ("n+*n", false),
        ("(n", false),
    ] {
        let chars: Vec<char> = s.chars().collect();
        assert_eq!(earley(&g, &chars).accepted(), ok, "earley on {s}");
        assert_eq!(lr_parse(&lr, s).is_ok(), ok, "lr on {s}");
        assert_eq!(
            peg_run(&peg_arith(), s, true).accepted,
            Ok(ok),
            "peg on {s}"
        );
    }
    assert_eq!(lr_parse(&lr, "n+n*n").unwrap().shape(), "(n + (n * n))");
}

#[test]
fn precedence_turns_an_ambiguous_grammar_into_a_table() {
    let g = Grammar::parse("E->E+E|E*E|(E)|n");
    assert!(build_slr(&g, None).conflict_count() > 0);
    let prec = Prec::new(&[('+', 1, Assoc::Left), ('*', 2, Assoc::Left)]);
    let lr = build_slr(&g, Some(&prec));
    assert_eq!(lr.conflict_count(), 0);
    assert_eq!(lr_parse(&lr, "n*n+n").unwrap().shape(), "((n * n) + n)");
}

#[test]
fn earley_counts_the_trees_of_an_ambiguous_grammar() {
    let g = Grammar::parse("S->SS|a");
    let input: Vec<char> = "aaaaa".chars().collect();
    let chart = earley(&g, &input);
    assert_eq!(count_trees(&g, &input, &chart), 14, "Catalan(4)");
    assert!(chart.items() > input.len());
}

#[test]
fn peg_goes_beyond_context_free_with_lookahead() {
    let g = peg_anbncn();
    assert_eq!(peg_run(&g, "aabbcc", true).accepted, Ok(true));
    assert_eq!(peg_run(&g, "aabbc", true).accepted, Ok(false));
    let parens = peg_run(&peg_parens(), "(()())", true);
    assert_eq!(parens.accepted, Ok(true));
    assert!(parens.steps > 0);
}

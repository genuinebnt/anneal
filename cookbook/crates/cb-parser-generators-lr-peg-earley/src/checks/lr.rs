//! FIRST and FOLLOW, a small SLR(1) table printed in full, precedence resolving an ambiguous grammar, and
//! conflicts reported for grammars that are not SLR(1).

use std::collections::BTreeSet;

use crate::checks::corpus;
use crate::grammar::Grammar;
use crate::lr::{build_slr, lr_parse, print_table};

/// NULLABLE, FIRST and FOLLOW of the arithmetic grammar.
pub fn first_follow() {
    let arith = corpus::arith();

    let nu = arith.nullable();
    let (fi, fo) = (arith.first(&nu), arith.follow(&nu, &arith.first(&nu)));
    println!("FIRST / FOLLOW for E->E+T|T; T->T*F|F; F->(E)|n");
    for n in 0..arith.names.len() {
        println!(
            "  {}: nullable={:<5} FIRST={:?} FOLLOW={:?}",
            arith.names[n], nu[n], fi[n], fo[n]
        );
    }
    assert_eq!(fi[0], BTreeSet::from(['(', 'n']));
    assert_eq!(fo[2], BTreeSet::from(['$', ')', '*', '+']));
}

/// A small SLR(1) table in full, the sizes of two real ones, and a parse tree.
pub fn lr_tables() {
    let arith = corpus::arith();
    let parens = corpus::parens();

    let tiny = build_slr(&Grammar::parse("E->E+n|n"), None);
    println!(
        "\nSLR(1) table for E->E+n|n ({} states, {} conflicts); s=shift r=reduce(rule#):",
        tiny.action.len(),
        tiny.conflicts.len()
    );
    for r in 0..tiny.g.rules.len() {
        println!("    rule {r}: {}", tiny.g.rule_text(r));
    }
    print_table(&tiny);
    assert!(tiny.conflicts.is_empty());

    let lr_arith = build_slr(&arith, None);
    let lr_parens = build_slr(&parens, None);
    assert!(lr_arith.conflicts.is_empty() && lr_parens.conflicts.is_empty());
    println!(
        "\nLR automaton sizes: arithmetic {} states, balanced parens {} states; both conflict-free (SLR(1))",
        lr_arith.action.len(),
        lr_parens.action.len()
    );
    let t = lr_parse(&lr_arith, "n+n*n").unwrap();
    println!("parse tree of n+n*n: {}", t.show(&arith));
    assert_eq!(t.shape(), "(n + (n * n))");
}

/// Yacc-style precedence and associativity turn an ambiguous grammar into a table.
pub fn precedence() {
    let ambig_expr = corpus::ambig_expr();
    let prec_full = corpus::prec_full();

    let raw = build_slr(&ambig_expr, None);
    let lr_prec = build_slr(&ambig_expr, Some(&prec_full));
    println!(
        "\nE->E+E|E-E|E*E|E^E|(E)|n: {} unresolved conflicts without precedence; with it: {} resolved, {} left",
        raw.conflicts.len(),
        lr_prec.resolved_by_precedence,
        lr_prec.conflicts.len()
    );
    assert!(raw.conflicts.iter().all(|c| c.kind == "shift/reduce") && !raw.conflicts.is_empty());
    assert!(lr_prec.conflicts.is_empty());
    for (s, want) in [
        ("n+n*n", "(n + (n * n))"),
        ("n*n+n", "((n * n) + n)"),
        ("n-n-n", "((n - n) - n)"),
        ("n^n^n", "(n ^ (n ^ n))"),
        ("(n+n)*n", "((n + n) * n)"),
        ("n+n*n^n-n", "((n + (n * (n ^ n))) - n)"),
    ] {
        let got = lr_parse(&lr_prec, s).unwrap().shape();
        println!("  {s:<10} => {got}");
        assert_eq!(got, want, "{s}");
    }
}

/// Conflicts reported for grammars that are not SLR(1): dangling else, palindromes, S->SS|a.
pub fn conflicts() {
    let dangling = corpus::dangling();
    let palin = corpus::palin();
    let ambig = corpus::ambig();

    let lr_dangling = build_slr(&dangling, None);
    println!(
        "\ndangling else S->iS|iSeS|a: {} conflict(s):",
        lr_dangling.conflicts.len()
    );
    for c in &lr_dangling.conflicts {
        println!(
            "  state {} on `{}`: {} {:?}",
            c.state, c.token, c.kind, c.acts
        );
    }
    assert!(
        lr_dangling
            .conflicts
            .iter()
            .any(|c| c.token == 'e' && c.kind == "shift/reduce")
    );
    // Default (shift) binds `else` to the nearest `if`.
    let t = lr_parse(&lr_dangling, "iiaea").unwrap();
    println!("  default-shift parse of iiaea: {}", t.show(&dangling));
    assert_eq!(t.show(&dangling), "(S i (S i (S a) e (S a)))");
    let lr_palin = build_slr(&palin, None);
    let lr_ambig = build_slr(&ambig, None);
    println!(
        "palindromes S->aSa|bSb|a|b|_ : {} conflicts (the middle is unknowable with 1 token of lookahead)",
        lr_palin.conflicts.len()
    );
    println!(
        "ambiguous  S->SS|a           : {} conflicts ({})",
        lr_ambig.conflicts.len(),
        lr_ambig
            .conflicts
            .iter()
            .map(|c| c.kind)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
            .join(", ")
    );
    assert!(!lr_palin.conflicts.is_empty() && !lr_ambig.conflicts.is_empty());
}

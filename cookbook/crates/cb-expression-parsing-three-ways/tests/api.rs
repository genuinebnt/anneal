//! The public API, used the way a reader would: parse one string with all four methods, and evaluate one.

use expression_parsing_three_ways::{METHOD_NAMES, evaluate, parenthesise};

#[test]
fn the_four_methods_give_the_same_tree() {
    let results = parenthesise("-2 ** 2 + f(a, b)[1].sq");
    for (name, r) in METHOD_NAMES.iter().zip(&results) {
        assert_eq!(r.as_deref(), Ok("((-(2 ** 2)) + f(a, b)[1].sq)"), "{name}");
    }
}

#[test]
fn an_error_comes_back_rendered_with_a_caret() {
    for r in parenthesise("1 + * 2") {
        let shown = r.unwrap_err();
        assert!(
            shown.starts_with("error: unexpected `*`\n --> 1:5\n"),
            "{shown}"
        );
        assert!(shown.contains("    ^ expected number"), "{shown}");
    }
}

#[test]
fn evaluate_uses_the_fixed_variables_and_functions() {
    assert_eq!(evaluate("-2 ** 2"), Ok(-4));
    assert_eq!(evaluate("max(a, b, c) + min(d, e)"), Ok(9));
    assert_eq!(evaluate("1 / (a - 3)"), Err("division by zero".into()));
    assert_eq!(
        evaluate("max"),
        Err("`max` is a function, not a number".into())
    );
    assert!(
        evaluate("a < b < c")
            .unwrap_err()
            .contains("non-associative")
    );
}

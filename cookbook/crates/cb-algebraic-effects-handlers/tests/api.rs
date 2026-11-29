//! The public API, used the way a reader would: parse a program and run it on each implementation.

use algebraic_effects_handlers::{on_check_stack, parse, run_cps, run_free, run_machine, show};

fn all_three(src: &str) -> String {
    let p = parse(src);
    let (c, _) = run_machine(&p, false);
    assert_eq!(run_cps(&p), c, "cps vs machine on {}", show(&p));
    assert_eq!(run_free(&p), c, "free vs machine on {}", show(&p));
    c.result.unwrap_or_else(|e| format!("error: {e}"))
}

#[test]
fn state_as_a_handler() {
    let src = "((handle (let a (perform get 0) (let _ (perform put (+ a 1)) (perform get 0)))
                 (return x (fn s (cons x s)))
                 (get u k (fn s ((k s) s)))
                 (put v k (fn s ((k 0) v)))) 41)";
    assert_eq!(on_check_stack(move || all_three(src)), "[42 . 42]");
}

#[test]
fn nondeterminism_resumes_twice() {
    let src = "(handle (+ (if (perform choose 0) 1 2) 10) (return x (cons x nil)) (choose u k (++ (k 0) (k 1))))";
    assert_eq!(on_check_stack(move || all_three(src)), "[12 11]");
    let (one_shot, _) = run_machine(&parse(src), true);
    assert!(
        one_shot.result.is_err(),
        "a one-shot continuation cannot do this"
    );
}

#[test]
fn printing_is_observable_too() {
    let p = parse("(handle (print (perform raise 1)) (return x x) (raise m k (k (+ m 1))))");
    let o = run_cps(&p);
    assert_eq!(o.log, vec!["2".to_string()]);
    assert_eq!(o.result, Ok("2".to_string()));
}

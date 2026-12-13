//! Substitution, alpha-equivalence and de Bruijn terms; the parser and printer round trip.

use std::fmt::Write;

use crate::debruijn::{D, db, from_db, to_db};
use crate::named::{alpha_eq, alpha_variant, app, lam, show, subst, var};
use crate::parser::{parse, pt};
use crate::random::{Rng, random_closed};

/// Capture-avoiding substitution on the classic example, alpha-equivalence, and one term in de Bruijn form.
pub fn demo_substitution() -> String {
    let mut out = String::new();
    writeln!(out, "-- capture-avoiding substitution").unwrap();
    let r = subst(&pt(r"\y. x"), "x", &var("y"));
    writeln!(out, "(\\y. x)[x := y] = {}", show(&r)).unwrap();
    assert_eq!(show(&r), r"\y'. y");
    assert!(alpha_eq(&pt(r"\a. \b. a b"), &pt(r"\p. \q. p q")));
    assert!(!alpha_eq(&pt(r"\a. \b. a b"), &pt(r"\a. \b. b a")));
    assert!(!alpha_eq(&pt(r"\a. a"), &pt(r"\a. b")));
    assert!(
        alpha_eq(&pt(r"\x. \x. x"), &pt(r"\a. \b. b")),
        "shadowing: the inner x wins"
    );
    // the classic wrong answer would be \y. y
    let naive_wrong = lam("y", var("y"));
    assert!(!alpha_eq(&r, &naive_wrong));
    let d = db(&pt(r"\x. \y. x (y x)"));
    writeln!(out, "de Bruijn of \\x. \\y. x (y x) = {d:?}").unwrap();
    assert_eq!(
        d,
        D::L(Box::new(D::L(Box::new(D::A(
            Box::new(D::V(1)),
            Box::new(D::A(Box::new(D::V(0)), Box::new(D::V(1))))
        )))))
    );
    out
}

/// 500 random terms print and parse back to themselves; malformed input is an error.
pub fn parse_print(r: &mut Rng) -> String {
    let mut out = String::new();
    for _ in 0..500 {
        let t = random_closed(r, 6);
        let s = show(&t);
        assert_eq!(parse(&s).unwrap(), t, "round trip failed for {s}");
    }
    assert_eq!(
        pt(r"\x y. x y z"),
        lam("x", lam("y", app(app(var("x"), var("y")), var("z"))))
    );
    assert!(parse(r"\x x").is_err() && parse("(x").is_err() && parse("x )").is_err());
    writeln!(out, "parser/printer round trip: 500 random terms OK").unwrap();
    out
}

/// On 1000 random pairs, alpha-equivalence is exactly equality of de Bruijn terms, and conversion round trips.
pub fn alpha_and_db(r: &mut Rng) -> String {
    let mut out = String::new();
    let mut open_ok = 0;
    for _ in 0..1000 {
        let t = random_closed(r, 6);
        let mut n = 0;
        let v = alpha_variant(&t, &mut vec![], &mut n);
        assert!(alpha_eq(&t, &v) && db(&t) == db(&v));
        let u = random_closed(r, 6);
        assert_eq!(
            alpha_eq(&t, &u),
            db(&t) == db(&u),
            "alpha_eq must coincide with de Bruijn equality"
        );
        // db round trip, with a free variable in the mix
        let open = app(var("f"), t.clone());
        let mut free = vec![];
        let d = to_db(&open, &mut vec![], &mut free);
        assert!(alpha_eq(&from_db(&d, 0, &free), &open));
        open_ok += 1;
    }
    writeln!(
        out,
        "alpha-equivalence == de Bruijn equality, db round trip with free vars: {open_ok} terms OK"
    )
    .unwrap();
    out
}

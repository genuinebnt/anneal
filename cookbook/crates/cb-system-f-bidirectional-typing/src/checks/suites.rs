//! The hand-written suites: programs the checker must accept (with their types), programs it must reject (with a
//! message fragment), the scope-escape rule, and the parser round trip on random terms.

use std::fmt::Write as _;

use crate::checks::differential::erase;
use crate::checks::generate::{Gen, Rng};
use crate::dk::{Dk, dk_check, dk_synth};
use crate::parser::{parse, parse_ty, pe, pty};
use crate::terms::show_e;
use crate::types::{show_norm, show_ty};

pub fn demo_and_suites() -> String {
    let mut out = String::new();
    writeln!(out, "-- accepted programs (synthesis or checking)").unwrap();
    let accept: &[(&str, &str)] = &[
        (r"\x:Int. x", "Int -> Int"),
        (r"/\a. \x:a. x", "forall a. a -> a"),
        (r"(/\a. \x:a. x)[Int] 3", "Int"),
        (r"\x. x", "^a -> ^a"),
        (r"(\x. x) 1", "Int"),
        (r"inc ((\x. x) 41)", "Int"),
        (r"({a = 1, b = true}).a", "Int"),
        (r"(\r:{a:Int}. r.a) {a = 1, b = true}", "Int"),
        (r"((\f. f 1) : (forall a. a -> a) -> Int) (\x. x)", "Int"),
        (
            r"((\f. if f true then f 1 else 2) : (forall a. a -> a) -> Int) (\x. x)",
            "Int",
        ),
        (r"(\f. f 1) inc", "Int"),
        (r"if true then {a = 1} else {a = 2}", "{a: Int}"),
    ];
    for (src, want) in accept {
        let got = dk_synth(&pe(src)).unwrap_or_else(|e| panic!("should accept `{src}`: {e}"));
        writeln!(out, "  {src:<68} : {}", show_norm(&got)).unwrap();
        assert_eq!(&show_norm(&got), want, "type of `{src}`");
    }
    // checking mode: the annotation does the work
    for (src, ty) in [
        (r"\x. x", "forall a. a -> a"),
        (r"\x. \y. x", "forall a. forall b. a -> b -> a"),
        (r"\f. \x. f (f x)", "forall a. (a -> a) -> a -> a"),
        (r"\r. r.a", "{a: Int} -> Int"),
        (r"\f. f 1", "(forall a. a -> a) -> Int"),
        (r"{a = \x. x, b = 2}", "{a: forall t. t -> t, b: Int}"),
        (r"\x. x", "Top -> Top"),
        (r"\x. {a = x, b = 1}", "Int -> {a: Int}"),
        (r"inc", "Int -> Top"),
    ] {
        dk_check(&pe(src), &pty(ty))
            .unwrap_or_else(|e| panic!("should check `{src}` against {ty}: {e}"));
    }
    writeln!(
        out,
        "-- rejected programs (with the expected message fragment)"
    )
    .unwrap();
    let reject: &[(&str, &str)] = &[
        (r"\x. x x", "occurs check"),
        (r"1 2", "not a function"),
        (r"(\x. x) 1 2", "not a function"),
        (r"inc true", "Bool is not a subtype of Int"),
        (r"{a = 1}.b", "no field `b`"),
        (r"(/\a. \x:a. x)[Int] true", "Bool is not a subtype of Int"),
        (r"(\x. x : forall a. a -> Int)", "not a subtype"),
        (
            r"((\x:Int. x) : Int -> Bool)",
            "Int is not a subtype of Bool",
        ),
        (r"y", "unbound variable `y`"),
        (r"(1 : b)", "unbound type variable `b`"),
        (r"if 1 then 2 else 3", "Int is not a subtype of Bool"),
        (r"if true then 1 else false", "Bool is not a subtype of Int"),
        (r"({a = 1} : {a: Int, b: Int})", "missing field `b`"),
        (
            r"\x. x.a",
            "cannot project `.a` from a value of unknown type",
        ),
        (r"((\x:Int. x) : forall a. a -> a)", "not a subtype"),
        (r"(\f. if f true then f 1 else 2) (\x. x)", "not a subtype"),
        (r"((\x:Int. x) : Int -> Int -> Int)", "not a subtype"),
        (r"3 [Int]", "cannot apply a type argument"),
        (r"(\x:{a:Int}. x.b)", "no field `b`"),
        (r"(\f:Top -> Int. f) (\x:Int. x)", "not a subtype"),
    ];
    for (src, frag) in reject {
        let err = match dk_synth(&pe(src)) {
            Ok(t) => panic!("`{src}` must be rejected but got {}", show_norm(&t)),
            Err(e) => e,
        };
        writeln!(out, "  {src:<48} => {err}").unwrap();
        assert!(
            err.contains(frag),
            "`{src}`: expected message containing `{frag}`, got `{err}`"
        );
    }
    writeln!(
        out,
        "  ({} accepted, {} rejected with the expected message)",
        accept.len(),
        reject.len()
    )
    .unwrap();
    // the scope-escape rule: a rigid variable can never leak into an outer existential
    let e = dk_check(&pe(r"\f. \x. f x"), &pty("forall a. (a -> a) -> a -> a"));
    assert!(e.is_ok());
    let leak = Dk::new().sub(&pty("forall a. a -> a"), &pty("Int -> Bool"));
    assert!(leak.is_err());
    out
}

pub fn parse_roundtrip(r: &mut Rng) -> String {
    let mut out = String::new();
    let mut g = Gen::new(r);
    for _ in 0..400 {
        let (t, e) = g.typed_term(3, true, 3);
        assert_eq!(
            parse_ty(&show_ty(&t)).unwrap(),
            t,
            "type round trip {}",
            show_ty(&t)
        );
        assert_eq!(
            parse(&show_e(&e)).unwrap(),
            e,
            "term round trip {}",
            show_e(&e)
        );
        let s = erase(&[], &e);
        assert_eq!(
            parse(&show_e(&s)).unwrap(),
            s,
            "erased term round trip {}",
            show_e(&s)
        );
    }
    writeln!(
        out,
        "-- parser and printer round trip: 400 random types, terms, erased terms"
    )
    .unwrap();
    out
}

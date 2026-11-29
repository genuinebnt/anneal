//! The standard library of encodings: Church and Scott numerals, booleans, pairs, lists, and recursion through Y
//! and Z. Library names in a source string are expanded by substitution, and results are decoded back to integers.

use crate::debruijn::{D, db};
use crate::named::{T, app, fv, lam, subst, var};
use crate::parser::pt;
use crate::reduce::{Out, Strat, run};

// ------------------------------------------------------------------ the standard library of encodings
const LIB: &[(&str, &str)] = &[
    ("id", r"\x. x"),
    ("true", r"\t f. t"),
    ("false", r"\t f. f"),
    ("not", r"\b. b false true"),
    ("and", r"\p q. p q p"),
    ("or", r"\p q. p p q"),
    ("zero", r"\f x. x"),
    ("succ", r"\n f x. f (n f x)"),
    ("add", r"\m n f x. m f (n f x)"),
    ("mul", r"\m n f. m (n f)"),
    ("exp", r"\m n. n m"),
    ("iszero", r"\n. n (\u. false) true"),
    ("pair", r"\a b s. s a b"),
    ("fst", r"\p. p (\a b. a)"),
    ("snd", r"\p. p (\a b. b)"),
    (
        "pred",
        r"\n. fst (n (\p. pair (snd p) (succ (snd p))) (pair zero zero))",
    ),
    ("sub", r"\m n. n pred m"),
    ("leq", r"\m n. iszero (sub m n)"),
    ("nil", r"\c n. n"),
    ("cons", r"\h t c n. c h (t c n)"),
    ("sum", r"\l. l add zero"),
    ("Y", r"\f. (\x. f (x x)) (\x. f (x x))"),
    ("Z", r"\f. (\x. f (\v. x x v)) (\x. f (\v. x x v))"),
    ("one", r"succ zero"),
    // factorial: normal order may use Y and a strict `if` because untaken branches are never evaluated.
    ("fact", r"Y (\self n. iszero n one (mul n (self (pred n))))"),
    // factorial for call-by-value: branches are thunks `\u. ..` forced by applying `id`; recursion through Z.
    (
        "fact_cbv",
        r"Z (\self n. iszero n (\u. one) (\u. mul n (self (pred n))) id)",
    ),
    // Scott encodings: data is its own case analysis. s_zero z s = z ; s_succ n z s = s n.
    ("s_zero", r"\z s. z"),
    ("s_succ", r"\n z s. s n"),
    ("s_pred", r"\n. n s_zero id"),
    ("s_add", r"Y (\self m n. m n (\p. s_succ (self p n)))"),
    ("s_nil", r"\n c. n"),
    ("s_cons", r"\h t n c. c h t"),
    ("s_len", r"Y (\self l. l zero (\h t. succ (self t)))"),
    ("omega", r"(\x. x x) (\x. x x)"),
];
/// Expand library names occurring free in `src` (definitions are closed, so substitution order is irrelevant).
pub(crate) fn lib(src: &str) -> T {
    let mut t = pt(src);
    loop {
        let names: Vec<String> = fv(&t)
            .into_iter()
            .filter(|n| LIB.iter().any(|(k, _)| k == n))
            .collect();
        if names.is_empty() {
            return t;
        }
        for n in names {
            let def = LIB.iter().find(|(k, _)| *k == n).unwrap().1;
            t = subst(&t, &n, &pt(def));
        }
    }
}
pub(crate) fn church(n: usize) -> T {
    let mut b = var("x");
    for _ in 0..n {
        b = app(var("f"), b);
    }
    lam("f", lam("x", b))
}
pub(crate) fn nf(t: &T) -> Option<T> {
    match run(t, Strat::Normal, 200_000, 100_000) {
        Out::Done(r, _) => Some(r),
        Out::Fuel(_) => None,
    }
}
pub(crate) fn decode_church(t: &T) -> Option<usize> {
    fn body(d: &D) -> Option<usize> {
        match d {
            D::V(0) => Some(0),
            D::A(f, a) if **f == D::V(1) => body(a).map(|n| n + 1),
            _ => None,
        }
    }
    match db(t) {
        D::L(b) => match *b {
            D::L(b2) => body(&b2),
            _ => None,
        },
        _ => None,
    }
}
pub(crate) fn decode_bool(t: &T) -> Option<bool> {
    match db(t) {
        D::L(b) => match *b {
            D::L(b2) => match *b2 {
                D::V(1) => Some(true),
                D::V(0) => Some(false),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
}
pub(crate) fn decode_scott(t: &T) -> Option<usize> {
    fn go(d: &D) -> Option<usize> {
        // \z s. z  |  \z s. s n   (n itself a Scott numeral, closed so its indices are untouched)
        let D::L(b) = d else { return None };
        let D::L(b2) = &**b else { return None };
        match &**b2 {
            D::V(1) => Some(0),
            D::A(f, n) if **f == D::V(0) => go(n).map(|k| k + 1),
            _ => None,
        }
    }
    go(&db(t))
}
pub(crate) fn church_of(src_expr: &str) -> usize {
    decode_church(&nf(&lib(src_expr)).expect("terminates"))
        .unwrap_or_else(|| panic!("not a Church numeral: {src_expr}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn church_numerals_decode_back_to_integers() {
        for n in 0..6 {
            assert_eq!(decode_church(&church(n)), Some(n));
        }
        assert_eq!(church_of("add one one"), 2);
    }

    #[test]
    fn library_names_expand_until_none_are_left() {
        assert!(fv(&lib("fact one")).is_empty());
    }

    #[test]
    fn scott_predecessor_is_one_step_of_case_analysis() {
        assert_eq!(
            decode_scott(&nf(&lib("s_pred (s_succ s_zero)")).unwrap()),
            Some(0)
        );
    }
}

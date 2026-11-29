//! The hand-written programs: the definitions and proofs the kernel must accept, the deliberately wrong programs it
//! must reject with the right message, and the hole, occurs-check and scope-escape cases.

use std::fmt::Write as _;

use crate::elab::Program;
const DEFS: &[(&str, &str, &str)] = &[
    (
        "plus",
        "Nat -> Nat -> Nat",
        r"\m n. natrec (\_. Nat) n (\k r. suc r) m",
    ),
    (
        "cong",
        "(A B : Type) -> (f : A -> B) -> (x y : A) -> Id A x y -> Id B (f x) (f y)",
        r"\A B f x y p. J A x (\y' _. Id B (f x) (f y')) (refl B (f x)) y p",
    ),
    (
        "sym",
        "(A : Type) -> (x y : A) -> Id A x y -> Id A y x",
        r"\A x y p. J A x (\y' _. Id A y' x) (refl A x) y p",
    ),
    (
        "trans",
        "(A : Type) -> (x y z : A) -> Id A x y -> Id A y z -> Id A x z",
        r"\A x y z p q. J A y (\z' _. Id A x z') p z q",
    ),
    (
        "transport",
        "(A : Type) -> (P : A -> Type) -> (x y : A) -> Id A x y -> P x -> P y",
        r"\A P x y p px. J A x (\y' _. P y') px y p",
    ),
    ("three_plus_four", "Id Nat (plus 3 4) 7", "refl Nat 7"),
    (
        "append",
        "(A : Type) -> (m n : Nat) -> Vec A m -> Vec A n -> Vec A (plus m n)",
        r"\A m n xs ys. vecrec A (\m' _. Vec A (plus m' n)) ys (\k x xs' r. cons A (plus k n) x r) m xs",
    ),
    (
        "vmap",
        "(A B : Type) -> (A -> B) -> (n : Nat) -> Vec A n -> Vec B n",
        r"\A B f n v. vecrec A (\n' _. Vec B n') (nil B) (\k x xs r. cons B k (f x) r) n v",
    ),
    (
        "v3",
        "Vec Nat 3",
        "cons Nat _ 7 (cons Nat _ 8 (cons Nat _ 9 (nil Nat)))",
    ),
    ("v6", "Vec Nat 6", "append Nat 3 3 v3 v3"),
    ("v6_inc", "Vec Nat 6", "vmap Nat Nat suc 6 v6"),
    (
        "plus_zero_r",
        "(n : Nat) -> Id Nat (plus n zero) n",
        r"\n. natrec (\n'. Id Nat (plus n' zero) n') (refl Nat zero) (\k ih. cong Nat Nat suc _ _ ih) n",
    ),
    (
        "plus_suc_r",
        "(a b : Nat) -> Id Nat (plus a (suc b)) (suc (plus a b))",
        r"\a b. natrec (\a'. Id Nat (plus a' (suc b)) (suc (plus a' b))) (refl Nat (suc b)) (\k ih. cong Nat Nat suc _ _ ih) a",
    ),
    (
        "plus_assoc",
        "(a b c : Nat) -> Id Nat (plus (plus a b) c) (plus a (plus b c))",
        r"\a b c. natrec (\a'. Id Nat (plus (plus a' b) c) (plus a' (plus b c))) (refl Nat (plus b c)) (\k ih. cong Nat Nat suc _ _ ih) a",
    ),
    (
        "plus_comm",
        "(a b : Nat) -> Id Nat (plus a b) (plus b a)",
        r"\a b. natrec (\a'. Id Nat (plus a' b) (plus b a')) (sym Nat _ _ (plus_zero_r b)) (\k ih. trans Nat (suc (plus k b)) (suc (plus b k)) (plus b (suc k)) (cong Nat Nat suc _ _ ih) (sym Nat _ _ (plus_suc_r b k))) a",
    ),
    ("comm_3_4", "Id Nat (plus 3 4) (plus 4 3)", "plus_comm 3 4"),
    (
        "vec_len_rewrite",
        "Vec Nat (plus 2 3) -> Vec Nat (plus 3 2)",
        r"\v. transport Nat (\n. Vec Nat n) (plus 2 3) (plus 3 2) (plus_comm 2 3) v",
    ),
    ("type_in_type", "Type", "Type"),
];
/// (program name, source type, source term, expected message fragment); each is checked after the good prelude.
const WRONG: &[(&str, &str, &str)] = &[
    ("Id Nat (plus 1 1) 3", "refl Nat 3", "type mismatch"),
    (
        "(n : Nat) -> Id Nat (plus n zero) n",
        r"\n. refl Nat n",
        "type mismatch",
    ),
    (
        "(a b : Nat) -> Id Nat (plus a b) (plus b a)",
        r"\a b. refl Nat (plus a b)",
        "type mismatch",
    ),
    ("Vec Nat 2", "cons Nat _ 1 (nil Nat)", "type mismatch"),
    ("Vec Nat 1", "cons Nat 1 1 (nil Nat)", "type mismatch"),
    ("Nat", "suc (nil Nat)", "type mismatch"),
    ("Nat", "suc zero zero", "expected a function"),
    ("Nat", "undefined_name", "unbound variable"),
    ("Nat -> Nat", r"\x. y", "unbound variable"),
    ("Nat", "_", "unsolved hole"),
    ("Nat", "?goal", "hole ?goal : Nat"),
    ("Type", "Id Nat zero Nat", "type mismatch"),
    (
        "(x y : Nat) -> Id Nat x y -> Id Nat y x",
        r"\x y p. p",
        "type mismatch",
    ),
    (
        "Nat -> Nat",
        r"natrec (\_. Nat) zero (\k r. r r)",
        "expected a function",
    ),
    (
        "(x y z : Nat) -> Id Nat x y -> Id Nat y z -> Id Nat x y",
        r"\x y z p q. q",
        "type mismatch",
    ),
    ("Nat -> Nat", r"\n. nil Nat", "type mismatch"),
    (
        "(A : Type) -> (n : Nat) -> Vec A n -> Vec A (suc n)",
        r"\A n v. v",
        "type mismatch",
    ),
    (
        "(m n : Nat) -> Vec Nat m -> Vec Nat n -> Vec Nat (plus n m)",
        r"\m n xs ys. append Nat m n xs ys",
        "type mismatch",
    ),
    ("Nat", r"(\x. x)", "cannot infer the type of a lambda"),
    (
        "Nat -> Nat",
        r"\n. natrec (\_. Nat) zero (\k r. n) 3 zero",
        "expected a function",
    ),
];

/// The definitions and proofs, then the wrong programs checked after them, on one growing `Program` (the wrong
/// programs see every definition, including `same_type`). Returns the report's first two sections.
pub fn test_programs() -> String {
    let mut p = Program::new();
    let mut out = show_program(&mut p);
    out += &test_wrong(&p);
    out
}

fn show_program(p: &mut Program) -> String {
    let mut out = String::new();
    for (name, ty, tm) in DEFS {
        p.define(name, ty, tm)
            .unwrap_or_else(|e| panic!("definition `{name}` should check: {e}"));
    }
    writeln!(out,
        "-- {} definitions accepted by the kernel (plus, cong, sym, trans, transport, append, vmap, plus_zero_r, plus_assoc, plus_comm, ...)",
        DEFS.len()
    ).unwrap();
    for src in [
        "plus 2 3",
        "v6_inc",
        "append Nat 1 2 (cons Nat _ 5 (nil Nat)) (cons Nat _ 6 (cons Nat _ 7 (nil Nat)))",
        "plus_assoc 1 2 3",
        "plus_comm 2 1",
    ] {
        let (nf, ty) = p.normalise(src).unwrap();
        writeln!(out, "   {src}\n      = {nf}\n      : {ty}").unwrap();
    }
    assert_eq!(p.normalise("plus 2 3").unwrap().0, "5");
    // computation inside types: Vec of `plus 2 3` and Vec of 5 are the same type
    p.define("same_type", "Vec Nat (plus 2 3) -> Vec Nat 5", r"\v. v")
        .unwrap();
    // a proof of an open statement is NOT a proof by computation: plus n zero does not reduce for variable n, and the kernel knows it
    assert!(
        p.define(
            "bad",
            "(n : Nat) -> Id Nat (plus n zero) n",
            r"\n. refl Nat n"
        )
        .is_err()
    );
    // the failed definition leaves the program unchanged
    assert!(p.normalise("bad").is_err());
    out
}

fn test_wrong(p: &Program) -> String {
    let mut out = String::new();
    writeln!(
        out,
        "-- {} deliberately wrong programs rejected",
        WRONG.len()
    )
    .unwrap();
    for (ty, tm, frag) in WRONG {
        let mut q = Program { top: p.top.clone() };
        let err = match q.define("wrong", ty, tm) {
            Ok(()) => panic!("`{tm}` : `{ty}` must be rejected"),
            Err(e) => e,
        };
        assert!(
            err.contains(frag),
            "`{tm}`: expected a message containing `{frag}`, got `{err}`"
        );
        writeln!(
            out,
            "   {tm:<56} -> {}",
            err.lines()
                .next()
                .unwrap()
                .chars()
                .take(100)
                .collect::<String>()
        )
        .unwrap();
    }
    // a typed hole reports its goal and the context
    let mut q = Program { top: p.top.clone() };
    let e = q
        .define("h", "(n : Nat) -> Id Nat (plus zero n) n", r"\n. ?proof")
        .unwrap_err();
    assert!(
        e.contains("hole ?proof : Id Nat n n") && e.contains("n : Nat"),
        "{e}"
    );
    writeln!(out, "   typed hole: {}", e.replace('\n', " |")).unwrap();
    out
}

pub fn test_holes_and_scope() -> String {
    let mut out = String::new();
    let mut q = Program::new();
    q.define("id", "(A : Type) -> A -> A", r"\A x. x").unwrap();
    q.define("ok", "Nat", "id _ 3").unwrap();
    assert_eq!(q.normalise("ok").unwrap().0, "3");
    // metas solved by unification inside a nested application
    q.define("pair_len", "Vec Nat 2", "cons _ _ 1 (cons _ _ 2 (nil _))")
        .unwrap();
    let mut rejected = |ty: &str, tm: &str, why: &str| {
        let err = q.define("wrong_hole", ty, tm).expect_err(tm);
        assert!(err.contains(why), "`{tm}`: expected `{why}`, got `{err}`");
    };
    // nothing constrains the second hole
    rejected("Nat", "id _ _", "unsolved hole");
    // occurs check: `refl Type _ : Id Type h h` forces h = ?X and then ?X = ?X -> Nat
    rejected(
        "((X : Type) -> Id Type X (X -> Nat) -> Nat) -> Nat",
        r"\k. k _ (refl Type _)",
        "occurs check",
    );
    // scope check: ?X is created OUTSIDE `\n`, so it cannot be solved by `Vec Nat n`
    rejected(
        "((X : Type) -> ((n : Nat) -> Id Type X (Vec Nat n)) -> Nat) -> Nat",
        r"\k. k _ (\n. refl Type _)",
        "scope check failed",
    );
    // eta for functions is part of definitional equality
    q.define(
        "eta",
        "Id (Nat -> Nat) suc (\\n. suc n)",
        r"refl (Nat -> Nat) suc",
    )
    .unwrap();
    writeln!(out,
        "-- holes: `_` solved by unification (id _ 3, cons _ _ 1 ..); unsolved, occurs-check and scope-escape holes rejected; eta accepted"
    ).unwrap();
    out
}

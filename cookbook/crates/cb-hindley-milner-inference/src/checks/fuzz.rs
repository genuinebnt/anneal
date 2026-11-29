//! The soundness and principality fuzz. Terms are built FROM a type, printed, parsed, inferred and run. The requested
//! type must be an instance of the principal type, and a program never gets stuck. Then the other way round: a
//! well-typed term used where an `int` is required must be rejected, with a span inside the source.

use std::fmt::Write as _;

use crate::checks::generate::{Rng, TermGen, ground, op};
use crate::eval::{conforms, run};
use crate::infer::{Infer, instance_of, principal};
use crate::parser::{parse, src};
use crate::syntax::{K, mk};
use crate::types::{Names, Ty, fun, list, pair, show_scheme, show_ty};

/// Runs both halves of the fuzz on one generator, in the old order, and returns the report's four lines.
pub fn fuzz(rng: &mut Rng) -> String {
    let (a, b) = (Ty::Rigid(0), Ty::Rigid(1));
    // Soundness / principality fuzz: terms built FROM a type, inferred, compared, and executed.
    let rigid_pool: Vec<Ty> = vec![
        fun(a.clone(), a.clone()),
        fun(a.clone(), fun(b.clone(), a.clone())),
        fun(fun(a.clone(), b.clone()), fun(a.clone(), b.clone())),
        fun(a.clone(), pair(a.clone(), a.clone())),
        fun(list(a.clone()), list(a.clone())),
        fun(pair(fun(a.clone(), b.clone()), a.clone()), b.clone()),
        fun(pair(a.clone(), b.clone()), pair(b.clone(), a.clone())),
        fun(
            fun(a.clone(), fun(b.clone(), Ty::Int)),
            fun(b.clone(), fun(a.clone(), Ty::Int)),
        ),
    ];
    let (mut generic_sizes, mut strictly_more_general, mut evaluated, mut total_unifs) =
        (0usize, 0usize, 0usize, 0usize);
    for i in 0..200 {
        let mut g = TermGen::new(rng);
        // (1) polymorphic target type: the principal type must be at least as general as the requested one.
        let t = rigid_pool[i % rigid_pool.len()].clone();
        // Some random choices dead-end (e.g. no way to get an `a`), so retry: the pool types are all inhabited.
        let e = (0..500)
            .find_map(|_| g.build(&t, 4))
            .expect("rigid targets in the pool are inhabited");
        let s = src(&e);
        generic_sizes += s.len();
        let p = principal(&s)
            .unwrap_or_else(|er| panic!("generated well-typed term rejected: {s}\n{}", er.msg));
        assert!(
            instance_of(&p.ty, &t, &mut vec![]),
            "`{}` is not an instance of principal `{}` for {s}",
            show_ty(&t, &mut Names::default(), 0),
            show_scheme(&p)
        );
        strictly_more_general += (show_ty(&p.ty, &mut Names::default(), 0)
            != show_ty(&t, &mut Names::default(), 0)) as usize;
        let v = run(&s).unwrap_or_else(|m| panic!("{m} in {s}"));
        assert!(conforms(&v, &ground(&t)));

        // (2) ground target: apply the term to generated arguments until a non-function remains, then run it.
        let t = g.ground_type(2);
        let Some(e) = g.build(&t, 4) else { continue };
        let (mut text, mut rest) = (src(&e), t.clone());
        while let Ty::Fun(pa, pr) = rest {
            let arg = g.build(&pa, 3).expect("ground types are inhabited");
            text = format!("({text} {})", src(&arg));
            rest = *pr;
        }
        let p = principal(&text)
            .unwrap_or_else(|er| panic!("generated well-typed term rejected: {text}\n{}", er.msg));
        assert!(
            instance_of(&p.ty, &rest, &mut vec![]),
            "principal `{}` vs expected `{}` for {text}",
            show_scheme(&p),
            show_ty(&rest, &mut Names::default(), 0)
        );
        let v = run(&text).unwrap_or_else(|m| panic!("{m} in {text}"));
        assert!(
            conforms(&v, &rest),
            "value {v} does not conform to its type for {text}"
        );
        evaluated += 1;
        let mut inf = Infer::new();
        let _ = inf.infer(&parse(&text).unwrap());
        total_unifs += inf.unifications;
    }
    let mut out = String::new();
    writeln!(
        out,
        "fuzz: 200 polymorphic-target terms inferred (avg {} chars) with the requested type an instance of the principal type",
        generic_sizes / 200
    )
    .unwrap();
    writeln!(
        out,
        "      {evaluated} ground-typed programs ({total_unifs} unifications) evaluated without getting stuck, value shape matches type"
    )
    .unwrap();

    // Ill-typed terms must be rejected: a well-typed term of type T used where an int is required.
    let (mut rejected_n, mut tried) = (0, 0);
    while tried < 200 {
        let mut g = TermGen::new(rng);
        let t = g.ground_type(2);
        if t == Ty::Int {
            continue;
        }
        let Some(e) = g.build(&t, 3) else { continue };
        let text = src(&op("+", e, mk(K::Int(1))));
        tried += 1;
        let er = principal(&text).expect_err(&text);
        assert!(
            er.msg.contains("expected `int`")
                || er.msg.contains("infinite type")
                || er.msg.contains("expected"),
            "{}",
            er.msg
        );
        assert!(er.lo < er.hi && er.hi <= text.len());
        rejected_n += 1;
    }
    writeln!(
        out,
        "      {rejected_n}/200 ill-typed terms (`t + 1` with t not an int) rejected with a source span"
    )
    .unwrap();
    writeln!(
        out,
        "      polymorphic results strictly more general than the requested type: {strictly_more_general}/200"
    )
    .unwrap();
    out
}

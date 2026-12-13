//! Checks for section 4: `appendo` forwards and backwards, cross-checked against the Prolog engine, factoring 12 by
//! running `mulo` backwards, and synthesising an expression from input/output examples.

use std::fmt::Write as _;

use crate::checks::Rng;
use crate::checks::prolog::{LISTS, list_text};
use crate::kanren::{addo, all, appendo, conj, eq, evalo, fresh2, from_peano, mulo, peano, run};
use crate::prolog::run_query;
use crate::terms::T::F;
use crate::terms::{T, atom, cons, list, num, show};

fn eval_expr(t: &T, x: usize) -> usize {
    match t {
        F(f, a) if f == "x" && a.is_empty() => x,
        F(f, a) if f == "one" && a.is_empty() => 1,
        F(f, a) if f == "two" && a.is_empty() => 2,
        F(f, a) if f == "plus" => eval_expr(&a[0], x) + eval_expr(&a[1], x),
        F(f, a) if f == "times" => eval_expr(&a[0], x) * eval_expr(&a[1], x),
        other => panic!("not an expression: {}", show(other)),
    }
}
pub(crate) fn kanren_section(rng: &mut Rng) -> String {
    let mut out = String::new();
    // appendo forwards and backwards
    let fwd = run(5, |q| {
        appendo(list(vec![atom("a"), atom("b")]), list(vec![atom("c")]), q)
    });
    writeln!(
        out,
        "  appendo([a,b],[c],Q)        forwards : {}",
        fwd.iter().map(show).collect::<Vec<_>>().join(" ")
    )
    .unwrap();
    assert_eq!(fwd.iter().map(show).collect::<Vec<_>>(), ["[a,b,c]"]);
    let back = run(100, |q| {
        fresh2(move |x, y| {
            conj(
                eq(q.clone(), list(vec![x.clone(), y.clone()])),
                appendo(x, y, list(vec![atom("a"), atom("b"), atom("c")])),
            )
        })
    });
    writeln!(
        out,
        "  appendo(X,Y,[a,b,c])        backwards: {}",
        back.iter().map(show).collect::<Vec<_>>().join(" ")
    )
    .unwrap();
    assert_eq!(back.len(), 4);
    let mid = run(10, |q| {
        appendo(
            q,
            list(vec![atom("c")]),
            list(vec![atom("a"), atom("b"), atom("c")]),
        )
    });
    assert_eq!(mid.iter().map(show).collect::<Vec<_>>(), ["[a,b]"]);
    let open = run(3, |q| {
        appendo(list(vec![atom("a")]), q, list(vec![atom("a"), atom("b")]))
    });
    assert_eq!(open.iter().map(show).collect::<Vec<_>>(), ["[b]"]);
    // cross-check against the Prolog engine on random lists
    let mut agree = 0;
    for _ in 0..200 {
        let n = rng.below(6) as usize;
        let v: Vec<i64> = (0..n).map(|_| rng.below(4) as i64).collect();
        let l = list(v.iter().map(|x| num(*x)).collect());
        let k = run(1000, |q| {
            fresh2({
                let l = l.clone();
                move |x, y| {
                    conj(
                        eq(q.clone(), cons(x.clone(), y.clone())),
                        appendo(x, y, l.clone()),
                    )
                }
            })
        });
        let p = run_query(LISTS, &format!("append(X,Y,{}).", list_text(&v)), 1000);
        let mut a: Vec<String> = k.iter().map(show).collect();
        let mut b: Vec<String> = p
            .sols
            .iter()
            .map(|s| show(&cons(s[0].1.clone(), s[1].1.clone())).to_string())
            .collect();
        a.sort();
        b.sort();
        assert_eq!(
            a, b,
            "miniKanren and the Prolog engine must agree on append"
        );
        agree += 1;
    }
    writeln!(
        out,
        "  miniKanren appendo agrees with the Prolog engine on {agree} random lists"
    )
    .unwrap();
    // relational arithmetic
    let sums = run(100, |q| {
        fresh2(move |x, y| {
            conj(
                eq(q.clone(), list(vec![x.clone(), y.clone()])),
                addo(x, y, peano(5)),
            )
        })
    });
    assert_eq!(sums.len(), 6);
    let prod = run(1, |q| mulo(peano(3), peano(4), q));
    assert_eq!(from_peano(&prod[0]), Some(12));
    let mut factors: Vec<(usize, usize)> = run(100, |q| {
        fresh2(move |x, y| {
            conj(
                eq(q.clone(), list(vec![x.clone(), y.clone()])),
                mulo(x, y, peano(12)),
            )
        })
    })
    .iter()
    .map(|t| {
        let F(_, a) = t else { panic!() };
        (
            from_peano(&a[0]).unwrap(),
            from_peano(&cons_tail(t)).unwrap(),
        )
    })
    .collect();
    factors.sort();
    writeln!(
        out,
        "  3 * 4 = {}; running mulo backwards, X * Y = 12 has solutions {factors:?}",
        from_peano(&prod[0]).unwrap()
    )
    .unwrap();
    assert_eq!(
        factors,
        vec![(1, 12), (2, 6), (3, 4), (4, 3), (6, 2), (12, 1)]
    );
    // program synthesis: find e with f(1)=3, f(2)=5, f(3)=7 by running the evaluator backwards
    let found = run(1, |q| {
        all(vec![
            evalo(q.clone(), peano(1), peano(3)),
            evalo(q.clone(), peano(2), peano(5)),
            evalo(q.clone(), peano(3), peano(7)),
        ])
    });
    let e = &found[0];
    writeln!(
        out,
        "  synthesised from examples f(1)=3, f(2)=5, f(3)=7: {}",
        show(e)
    )
    .unwrap();
    for x in 1..=3 {
        assert_eq!(eval_expr(e, x), 2 * x + 1);
    }
    assert_eq!(
        eval_expr(e, 10),
        21,
        "the synthesised program generalises: it is 2x+1"
    );
    out
}
fn cons_tail(t: &T) -> T {
    // [X,Y] encoded as '.'(X,'.'(Y,[])) : the second element
    let F(_, a) = t else { panic!() };
    let F(_, b) = &a[1] else { panic!() };
    b[0].clone()
}

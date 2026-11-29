//! An s-expression reader, so programs can be written as text: `(let a 3 (letrec f (n) ... (f 4)))`.

use std::rc::Rc;

use crate::lang::{E, Op, app, if_, lam, let_, name, prim};

enum Sx {
    Atom(String),
    List(Vec<Sx>),
}
fn read_sx(toks: &[String], i: &mut usize) -> Sx {
    let t = &toks[*i];
    *i += 1;
    if t != "(" {
        return Sx::Atom(t.clone());
    }
    let mut items = vec![];
    while toks[*i] != ")" {
        items.push(read_sx(toks, i));
    }
    *i += 1;
    Sx::List(items)
}
fn from_sx(s: &Sx) -> E {
    let atom = |s: &Sx| match s {
        Sx::Atom(a) => name(a),
        Sx::List(_) => panic!("name expected"),
    };
    let names = |s: &Sx| match s {
        Sx::List(v) => v.iter().map(atom).collect::<Vec<_>>(),
        Sx::Atom(_) => panic!("parameter list expected"),
    };
    match s {
        Sx::Atom(a) => a.parse().map(E::Int).unwrap_or_else(|_| E::Var(name(a))),
        Sx::List(v) => {
            let head = match &v[0] {
                Sx::Atom(a) => a.as_str(),
                Sx::List(_) => "",
            };
            let at = |i: usize| from_sx(&v[i]);
            match head {
                "+" => prim(Op::Add, at(1), at(2)),
                "-" => prim(Op::Sub, at(1), at(2)),
                "*" => prim(Op::Mul, at(1), at(2)),
                "<" => prim(Op::Lt, at(1), at(2)),
                "if" => if_(at(1), at(2), at(3)),
                "fn" => lam(names(&v[1]), at(2)),
                "let" => let_(atom(&v[1]), at(2), at(3)),
                "letrec" => E::LetRec(atom(&v[1]), names(&v[2]), Rc::new(at(3)), Box::new(at(4))),
                "halt" => E::Halt(Box::new(at(1))),
                _ => app(at(0), v[1..].iter().map(from_sx).collect()),
            }
        }
    }
}
pub(crate) fn parse(src: &str) -> E {
    let toks: Vec<String> = src
        .replace('(', " ( ")
        .replace(')', " ) ")
        .split_whitespace()
        .map(String::from)
        .collect();
    let mut i = 0;
    let e = from_sx(&read_sx(&toks, &mut i));
    assert_eq!(i, toks.len(), "trailing input");
    e
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::show;

    #[test]
    fn printing_and_reading_round_trip() {
        for src in [
            "(let a 3 (letrec sum (n) (if (< n 1) 0 (+ (* a n) (sum (- n 1)))) (sum 4)))",
            "((fn (x y) (+ x y)) 1 2)",
            "(if 0 1 (halt 2))",
        ] {
            let e = parse(src);
            assert_eq!(parse(&show(&e)), e, "{src}");
        }
    }

    #[test]
    fn a_number_is_a_literal_and_anything_else_a_name() {
        assert_eq!(parse("42"), E::Int(42));
        assert!(matches!(parse("x42"), E::Var(_)));
    }
}

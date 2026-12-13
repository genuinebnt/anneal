//! The language, written as s-expressions: integers, lists, functions, `let`, `if`, `match`, `print`,
//! `(perform op v)` and `(handle body (return x e) (op p k e') ...)`. A reader, a parser and a printer that
//! round-trips.

use std::rc::Rc;

/// A name: a variable, a function or an operation.
pub type Name = Rc<str>;
/// A shared expression: the tree is immutable, and every implementation clones subtrees freely.
pub type T = Rc<E>;
/// A primitive on integers.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Lt,
}
/// An expression. `parse` builds one, `show` prints it back.
#[derive(Debug, PartialEq)]
pub enum E {
    Int(i64),
    Var(Name),
    Prim(Op, T, T),
    If(T, T, T),
    Fn(Name, T),
    App(T, T),
    Let(Name, T, T),
    /// (function, parameter, function body, rest)
    Rec(Name, Name, T, T),
    Nil,
    Cons(T, T),
    /// (list, if empty, head name, tail name, otherwise)
    Match(T, T, Name, Name, T),
    Append(T, T),
    /// append the value to the output log and return it
    Print(T),
    Perform(Name, T),
    Handle(T, Rc<Handler>),
}
/// A handler: its `return` clause and one clause per operation it handles.
#[derive(Debug, PartialEq)]
pub struct Handler {
    pub(crate) ret: (Name, T),
    clauses: Vec<Clause>,
}
/// `(op p k body)`: run `body` with the argument as `p` and the continuation as `k`.
#[derive(Debug, PartialEq)]
pub struct Clause {
    op: Name,
    pub(crate) param: Name,
    pub(crate) k: Name,
    pub(crate) body: T,
}
impl Handler {
    pub(crate) fn clause(&self, op: &str) -> Option<&Clause> {
        self.clauses.iter().find(|c| &*c.op == op)
    }
}

// parser: s-expressions
pub(crate) enum Sx {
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
fn atom(s: &Sx) -> Name {
    match s {
        Sx::Atom(a) => a.as_str().into(),
        Sx::List(_) => panic!("name expected"),
    }
}
fn from_sx(s: &Sx) -> T {
    Rc::new(match s {
        Sx::Atom(a) if a == "nil" => E::Nil,
        Sx::Atom(a) => a
            .parse()
            .map(E::Int)
            .unwrap_or_else(|_| E::Var(a.as_str().into())),
        Sx::List(v) => {
            let head = match &v[0] {
                Sx::Atom(a) => a.as_str(),
                Sx::List(_) => "",
            };
            let at = |i: usize| from_sx(&v[i]);
            let op = |o| E::Prim(o, at(1), at(2));
            match head {
                "+" => op(Op::Add),
                "-" => op(Op::Sub),
                "*" => op(Op::Mul),
                "<" => op(Op::Lt),
                "if" => E::If(at(1), at(2), at(3)),
                "fn" => E::Fn(atom(&v[1]), at(2)),
                "let" => E::Let(atom(&v[1]), at(2), at(3)),
                "rec" => E::Rec(atom(&v[1]), atom(&v[2]), at(3), at(4)),
                "cons" => E::Cons(at(1), at(2)),
                "match" => E::Match(at(1), at(2), atom(&v[3]), atom(&v[4]), at(5)),
                "++" => E::Append(at(1), at(2)),
                "print" => E::Print(at(1)),
                "perform" => E::Perform(atom(&v[1]), at(2)),
                "handle" => {
                    let (mut ret, mut clauses) = (None, vec![]);
                    for c in &v[2..] {
                        let Sx::List(c) = c else {
                            panic!("clause expected")
                        };
                        if matches!(&c[0], Sx::Atom(a) if a == "return") {
                            ret = Some((atom(&c[1]), from_sx(&c[2])));
                        } else {
                            clauses.push(Clause {
                                op: atom(&c[0]),
                                param: atom(&c[1]),
                                k: atom(&c[2]),
                                body: from_sx(&c[3]),
                            });
                        }
                    }
                    E::Handle(
                        at(1),
                        Rc::new(Handler {
                            ret: ret.expect("a handler needs a return clause"),
                            clauses,
                        }),
                    )
                }
                _ => {
                    assert_eq!(v.len(), 2, "application takes one argument");
                    E::App(at(0), at(1))
                }
            }
        }
    })
}
pub fn parse(src: &str) -> T {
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
pub fn show(e: &E) -> String {
    match e {
        E::Int(k) => k.to_string(),
        E::Var(x) => x.to_string(),
        E::Prim(o, a, b) => format!(
            "({} {} {})",
            match o {
                Op::Add => "+",
                Op::Sub => "-",
                Op::Mul => "*",
                Op::Lt => "<",
            },
            show(a),
            show(b)
        ),
        E::If(c, t, f) => format!("(if {} {} {})", show(c), show(t), show(f)),
        E::Fn(x, b) => format!("(fn {x} {})", show(b)),
        E::App(f, a) => format!("({} {})", show(f), show(a)),
        E::Let(x, d, b) => format!("(let {x} {} {})", show(d), show(b)),
        E::Rec(f, x, b, r) => format!("(rec {f} {x} {} {})", show(b), show(r)),
        E::Nil => "nil".into(),
        E::Cons(a, b) => format!("(cons {} {})", show(a), show(b)),
        E::Match(l, n, h, t, c) => format!("(match {} {} {h} {t} {})", show(l), show(n), show(c)),
        E::Append(a, b) => format!("(++ {} {})", show(a), show(b)),
        E::Print(a) => format!("(print {})", show(a)),
        E::Perform(o, a) => format!("(perform {o} {})", show(a)),
        E::Handle(b, h) => {
            let cs: String = h
                .clauses
                .iter()
                .map(|c| format!(" ({} {} {} {})", c.op, c.param, c.k, show(&c.body)))
                .collect();
            format!(
                "(handle {} (return {} {}){cs})",
                show(b),
                h.ret.0,
                show(&h.ret.1)
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_printer_and_the_parser_round_trip() {
        for src in [
            "(+ 1 (perform get 0))",
            "(handle (perform raise 1) (return x x) (raise m k (k 7)))",
            "(rec f n (if (< n 1) nil (cons n (f (- n 1)))) (f 3))",
        ] {
            let e = parse(src);
            assert_eq!(parse(&show(&e)), e, "{src}");
        }
    }

    #[test]
    fn a_handler_finds_its_clause_by_operation() {
        let e = parse("(handle 1 (return x x) (get u k (k 0)) (put v k (k 0)))");
        let E::Handle(_, h) = &*e else {
            panic!("expected a handle")
        };
        assert!(h.clause("get").is_some() && h.clause("put").is_some());
        assert!(
            h.clause("yield").is_none(),
            "an op the handler does not mention passes through"
        );
    }
}

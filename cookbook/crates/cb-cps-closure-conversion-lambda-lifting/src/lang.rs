//! The language: integers, n-ary lambdas, `let`, `letrec`, `if` (non-zero is true) and four operators, plus `halt`,
//! which only CPS output contains. Small builders, the children of a node, its size, and a printer back to
//! s-expressions.

use std::rc::Rc;

pub(crate) type Name = Rc<str>;
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Op {
    Add,
    Sub,
    Mul,
    Lt,
}
impl Op {
    pub(crate) fn apply(self, a: i64, b: i64) -> i64 {
        match self {
            Op::Add => a.wrapping_add(b),
            Op::Sub => a.wrapping_sub(b),
            Op::Mul => a.wrapping_mul(b),
            Op::Lt => i64::from(a < b),
        }
    }
    fn text(self) -> &'static str {
        match self {
            Op::Add => "+",
            Op::Sub => "-",
            Op::Mul => "*",
            Op::Lt => "<",
        }
    }
}
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum E {
    Int(i64),
    Var(Name),
    Prim(Op, Box<E>, Box<E>),
    If(Box<E>, Box<E>, Box<E>),
    Lam(Vec<Name>, Rc<E>),
    App(Box<E>, Vec<E>),
    Let(Name, Box<E>, Box<E>),
    /// (name, params, function body, rest)
    LetRec(Name, Vec<Name>, Rc<E>, Box<E>),
    /// only produced by CPS: stop with this value
    Halt(Box<E>),
}
pub(crate) fn name(s: &str) -> Name {
    s.into()
}
pub(crate) fn var(n: &Name) -> E {
    E::Var(n.clone())
}
pub(crate) fn app(f: E, args: Vec<E>) -> E {
    E::App(Box::new(f), args)
}
pub(crate) fn lam(ps: Vec<Name>, body: E) -> E {
    E::Lam(ps, Rc::new(body))
}
pub(crate) fn let_(x: Name, d: E, body: E) -> E {
    E::Let(x, Box::new(d), Box::new(body))
}
pub(crate) fn prim(op: Op, a: E, b: E) -> E {
    E::Prim(op, Box::new(a), Box::new(b))
}
pub(crate) fn if_(c: E, t: E, e: E) -> E {
    E::If(Box::new(c), Box::new(t), Box::new(e))
}
pub(crate) fn kids(e: &E) -> Vec<&E> {
    match e {
        E::Int(_) | E::Var(_) => vec![],
        E::Prim(_, a, b) => vec![a, b],
        E::If(a, b, c) => vec![a, b, c],
        E::Lam(_, b) => vec![b],
        E::App(f, a) => std::iter::once(&**f).chain(a).collect(),
        E::Let(_, d, b) => vec![d, b],
        E::LetRec(_, _, fb, rest) => vec![fb, rest],
        E::Halt(a) => vec![a],
    }
}
pub(crate) fn size(e: &E) -> usize {
    1 + kids(e).iter().map(|k| size(k)).sum::<usize>()
}
pub(crate) fn show(e: &E) -> String {
    let list = |v: &[Name]| v.join(" ");
    match e {
        E::Int(k) => k.to_string(),
        E::Var(x) => x.to_string(),
        E::Prim(o, a, b) => format!("({} {} {})", o.text(), show(a), show(b)),
        E::If(c, t, f) => format!("(if {} {} {})", show(c), show(t), show(f)),
        E::Lam(ps, b) => format!("(fn ({}) {})", list(ps), show(b)),
        E::App(f, a) => format!(
            "({})",
            std::iter::once(show(f))
                .chain(a.iter().map(show))
                .collect::<Vec<_>>()
                .join(" ")
        ),
        E::Let(x, d, b) => format!("(let {x} {} {})", show(d), show(b)),
        E::LetRec(f, ps, fb, rest) => {
            format!("(letrec {f} ({}) {} {})", list(ps), show(fb), show(rest))
        }
        E::Halt(a) => format!("(halt {})", show(a)),
    }
}

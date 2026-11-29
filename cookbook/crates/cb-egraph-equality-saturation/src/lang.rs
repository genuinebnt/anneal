//! The language: integer terms over `+`, `*`, `-` and `<<`, with variables and constants, written as
//! s-expressions (`(+ x (* y 2))`). All arithmetic wraps (Z/2^64), so rewrites such as `x*2 = x<<1` stay sound
//! even on overflow.

use std::fmt;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Op {
    Num(i64),
    Var(u8),
    Add,
    Mul,
    Sub,
    Shl,
}

const VAR_NAMES: &str = "xyzabcdw";

/// Wrapping semantics everywhere (evaluator, constant folding, rule soundness): rewrites such as `x*2 = x<<1` and
/// distributivity hold in Z/2^64 so they stay valid even on overflow.
pub(crate) fn apply(op: Op, a: &[i64]) -> i64 {
    match op {
        Op::Num(c) => c,
        Op::Var(_) => panic!("apply on var"),
        Op::Add => a[0].wrapping_add(a[1]),
        Op::Mul => a[0].wrapping_mul(a[1]),
        Op::Sub => a[0].wrapping_sub(a[1]),
        Op::Shl => a[0].wrapping_shl(a[1] as u32),
    }
}

/// A concrete (tree) term.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Term {
    pub(crate) op: Op,
    pub(crate) kids: Vec<Term>,
}

impl Term {
    pub(crate) fn leaf(op: Op) -> Term {
        Term { op, kids: vec![] }
    }
    pub(crate) fn node(op: Op, a: Term, b: Term) -> Term {
        Term {
            op,
            kids: vec![a, b],
        }
    }
    pub fn eval(&self, env: &[i64]) -> i64 {
        match self.op {
            Op::Num(c) => c,
            Op::Var(i) => env[i as usize],
            op => {
                let args: Vec<i64> = self.kids.iter().map(|k| k.eval(env)).collect();
                apply(op, &args)
            }
        }
    }
    pub fn size(&self) -> usize {
        1 + self.kids.iter().map(Term::size).sum::<usize>()
    }
}

impl fmt::Display for Term {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.op {
            Op::Num(c) => write!(f, "{c}"),
            Op::Var(i) => write!(f, "{}", VAR_NAMES.as_bytes()[i as usize] as char),
            op => {
                let s = match op {
                    Op::Add => "+",
                    Op::Mul => "*",
                    Op::Sub => "-",
                    _ => "<<",
                };
                write!(f, "({s} {} {})", self.kids[0], self.kids[1])
            }
        }
    }
}

pub(crate) enum Sexp {
    Atom(String),
    List(Vec<Sexp>),
}

pub(crate) fn parse_sexp(s: &str) -> Sexp {
    let spaced = s.replace('(', " ( ").replace(')', " ) ");
    let toks: Vec<&str> = spaced.split_whitespace().collect();
    let mut pos = 0;
    let r = read_sexp(&toks, &mut pos);
    assert_eq!(pos, toks.len(), "trailing tokens in {s}");
    r
}

fn read_sexp(t: &[&str], pos: &mut usize) -> Sexp {
    let tok = t[*pos];
    *pos += 1;
    if tok == "(" {
        let mut v = vec![];
        while t[*pos] != ")" {
            v.push(read_sexp(t, pos));
        }
        *pos += 1;
        Sexp::List(v)
    } else {
        Sexp::Atom(tok.to_string())
    }
}

pub(crate) fn op_of(name: &str) -> Op {
    match name {
        "+" => Op::Add,
        "*" => Op::Mul,
        "-" => Op::Sub,
        "<<" => Op::Shl,
        _ => {
            if let Ok(c) = name.parse::<i64>() {
                Op::Num(c)
            } else {
                Op::Var(
                    VAR_NAMES
                        .find(name)
                        .unwrap_or_else(|| panic!("unknown atom {name}")) as u8,
                )
            }
        }
    }
}

pub fn parse_term(s: &str) -> Term {
    fn go(s: &Sexp) -> Term {
        match s {
            Sexp::Atom(a) => Term::leaf(op_of(a)),
            Sexp::List(l) => {
                let Sexp::Atom(h) = &l[0] else {
                    panic!("head must be an operator")
                };
                Term {
                    op: op_of(h),
                    kids: l[1..].iter().map(go).collect(),
                }
            }
        }
    }
    go(&parse_sexp(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printing_and_parsing_round_trip() {
        for src in ["x", "-1", "(+ x (* y 2))", "(<< (- a b) 3)"] {
            assert_eq!(parse_term(src).to_string(), src);
        }
    }

    #[test]
    fn arithmetic_wraps_instead_of_overflowing() {
        assert_eq!(apply(Op::Add, &[i64::MAX, 1]), i64::MIN);
        assert_eq!(apply(Op::Mul, &[i64::MAX, 2]), -2);
        // so `x*2 = x<<1` holds for every x, even at the edges
        assert_eq!(
            apply(Op::Mul, &[i64::MIN + 3, 2]),
            apply(Op::Shl, &[i64::MIN + 3, 1])
        );
    }
}

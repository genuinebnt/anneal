//! The IR: a heap language with `x = new` (an allocation site), `x = null`, `x = y`, `x = y.f`, `x.f = y`,
//! `x = call f(y)` and a non-deterministic `if`. `B` hands out statement ids and sites, `parse` reads the demos'
//! one-statement-per-line text, and `make_func` builds the four kinds of callee.

use std::collections::BTreeSet;

/// Pointer fields per object.
pub(crate) const NF: usize = 2;

type Var = usize;
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Op {
    New { x: Var, site: u32 },
    Null { x: Var },
    Copy { x: Var, y: Var },
    Load { x: Var, y: Var, f: usize },
    Store { x: Var, f: usize, y: Var },
    Call { x: Var, func: usize, arg: Var },
    If(Vec<Stmt>, Vec<Stmt>),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Stmt {
    pub(crate) id: usize,
    pub(crate) op: Op,
}

/// Locals: 0 = parameter, 1 = return value, the rest are temporaries. Bodies contain no calls and no `if`.
pub(crate) struct Func {
    pub(crate) nlocals: usize,
    pub(crate) body: Vec<Stmt>,
}
pub(crate) struct Prog {
    pub(crate) nvars: usize,
    pub(crate) funcs: Vec<Func>,
    pub(crate) body: Vec<Stmt>,
}

/// Hands out unique statement ids and allocation sites.
#[derive(Default)]
pub(crate) struct B {
    id: usize,
    site: u32,
}

impl B {
    pub(crate) fn st(&mut self, op: Op) -> Stmt {
        self.id += 1;
        Stmt { id: self.id, op }
    }
    pub(crate) fn new_obj(&mut self, x: Var) -> Stmt {
        self.site += 1;
        let site = self.site;
        self.st(Op::New { x, site })
    }
}

fn var(s: &str) -> Var {
    s.trim().trim_start_matches('x').parse().expect("var")
}

/// Line parser: `x0 = new`, `x0 = null`, `x1 = x0`, `x1 = x0.1`, `x0.1 = x1`, `x2 = call f0(x1)`.
pub(crate) fn parse(src: &str, b: &mut B) -> Vec<Stmt> {
    let mut out = vec![];
    for line in src.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (lhs, rhs) = line.split_once(" = ").expect("assignment");
        let op = if let Some((x, f)) = lhs.split_once('.') {
            Op::Store {
                x: var(x),
                f: f.parse().unwrap(),
                y: var(rhs),
            }
        } else if rhs == "new" {
            out.push(b.new_obj(var(lhs)));
            continue;
        } else if rhs == "null" {
            Op::Null { x: var(lhs) }
        } else if let Some(call) = rhs.strip_prefix("call f") {
            let (f, arg) = call.split_once('(').unwrap();
            Op::Call {
                x: var(lhs),
                func: f.parse().unwrap(),
                arg: var(arg.trim_end_matches(')')),
            }
        } else if let Some((y, f)) = rhs.split_once('.') {
            Op::Load {
                x: var(lhs),
                y: var(y),
                f: f.parse().unwrap(),
            }
        } else {
            Op::Copy {
                x: var(lhs),
                y: var(rhs),
            }
        };
        out.push(b.st(op));
    }
    out
}

pub(crate) fn show(stmts: &[Stmt], ind: usize, out: &mut String) {
    let pad = " ".repeat(ind);
    for s in stmts {
        match &s.op {
            Op::New { x, site } => out.push_str(&format!("{pad}x{x} = new o{site}\n")),
            Op::Null { x } => out.push_str(&format!("{pad}x{x} = null\n")),
            Op::Copy { x, y } => out.push_str(&format!("{pad}x{x} = x{y}\n")),
            Op::Load { x, y, f } => out.push_str(&format!("{pad}x{x} = x{y}.{f}\n")),
            Op::Store { x, f, y } => out.push_str(&format!("{pad}x{x}.{f} = x{y}\n")),
            Op::Call { x, func, arg } => {
                out.push_str(&format!("{pad}x{x} = call f{func}(x{arg})\n"))
            }
            Op::If(a, b) => {
                out.push_str(&format!("{pad}if ? {{\n"));
                show(a, ind + 2, out);
                out.push_str(&format!("{pad}}} else {{\n"));
                show(b, ind + 2, out);
                out.push_str(&format!("{pad}}}\n"));
            }
        }
    }
}

pub(crate) fn make_func(kind: usize, b: &mut B) -> Func {
    match kind {
        0 => Func {
            nlocals: 2,
            body: vec![b.st(Op::Copy { x: 1, y: 0 })],
        }, // identity
        1 => Func {
            // wrap: returns a fresh box holding the argument
            nlocals: 3,
            body: vec![
                b.new_obj(2),
                b.st(Op::Store { x: 2, f: 0, y: 0 }),
                b.st(Op::Copy { x: 1, y: 2 }),
            ],
        },
        2 => Func {
            nlocals: 2,
            body: vec![b.st(Op::Load { x: 1, y: 0, f: 0 })],
        }, // getter
        _ => Func {
            nlocals: 2,
            body: vec![b.new_obj(1)],
        }, // factory
    }
}

/// The pairs `(x, y)` with `x < y < n` for which `f` holds: how every analysis turns its answer into may-alias pairs.
pub(crate) fn pairs_of(
    n: usize,
    mut f: impl FnMut(usize, usize) -> bool,
) -> BTreeSet<(usize, usize)> {
    let mut s = BTreeSet::new();
    for x in 0..n {
        for y in x + 1..n {
            if f(x, y) {
                s.insert((x, y));
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parser_reads_every_statement_form_and_show_prints_it_back() {
        let mut b = B::default();
        let src = "x0 = new\nx1 = null\nx2 = x0\nx3 = x0.1\nx0.1 = x2\nx4 = call f0(x2)";
        let stmts = parse(src, &mut b);
        let mut out = String::new();
        show(&stmts, 0, &mut out);
        assert_eq!(
            out,
            "x0 = new o1\nx1 = null\nx2 = x0\nx3 = x0.1\nx0.1 = x2\nx4 = call f0(x2)\n"
        );
    }

    #[test]
    fn every_statement_gets_its_own_id_and_every_new_its_own_site() {
        let mut b = B::default();
        let stmts = parse("x0 = new\nx1 = x0\nx2 = new", &mut b);
        let ids: Vec<usize> = stmts.iter().map(|s| s.id).collect();
        assert_eq!(ids, vec![1, 2, 3]);
        assert_eq!(stmts[2].op, Op::New { x: 2, site: 2 });
    }

    #[test]
    fn pairs_are_unordered_and_never_a_variable_with_itself() {
        let all = pairs_of(3, |_, _| true);
        assert_eq!(
            all.into_iter().collect::<Vec<_>>(),
            vec![(0, 1), (0, 2), (1, 2)]
        );
    }
}

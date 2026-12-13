//! A small Prolog-style reader for terms, clauses, queries and rules. Variables start with an upper-case letter or
//! `_`, infix operators (`=`, `is`, `<`, `+`, `*`, ...) parse by precedence, and `[a,b|T]` is list syntax. Each clause
//! gets its variables renumbered from 0, so the engine can rename it apart by shifting.

use std::collections::HashMap;

use crate::terms::T::{F, V};
use crate::terms::{T, app, atom, cons, nil, vars_of};

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Atom(String),
    Var(String),
    Punct(String),
}
fn tokenize(src: &str) -> Vec<Tok> {
    let cs: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut out = vec![];
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '%' {
            while i < cs.len() && cs[i] != '\n' {
                i += 1;
            }
        } else if c.is_alphanumeric() || c == '_' {
            let st = i;
            while i < cs.len() && (cs[i].is_alphanumeric() || cs[i] == '_') {
                i += 1;
            }
            let w: String = cs[st..i].iter().collect();
            out.push(if c.is_uppercase() || c == '_' {
                Tok::Var(w)
            } else {
                Tok::Atom(w)
            });
        } else {
            let three: String = cs[i..(i + 3).min(cs.len())].iter().collect();
            let two: String = cs[i..(i + 2).min(cs.len())].iter().collect();
            let p = if ["=:=", "=\\="].contains(&three.as_str()) {
                three
            } else if [":-", "\\+", "\\=", "=<", ">="].contains(&two.as_str()) {
                two
            } else {
                c.to_string()
            };
            i += p.len();
            out.push(Tok::Punct(p));
        }
    }
    out
}
pub(crate) struct Parser {
    toks: Vec<Tok>,
    pos: usize,
    pub(crate) names: HashMap<String, usize>,
    pub(crate) order: Vec<String>,
    next_anon: usize,
}
const INFIX: [(&str, u8); 14] = [
    ("=", 7),
    ("\\=", 7),
    ("<", 7),
    (">", 7),
    ("=<", 7),
    (">=", 7),
    ("=:=", 7),
    ("=\\=", 7),
    ("is", 7),
    ("+", 5),
    ("-", 5),
    ("*", 4),
    ("/", 4),
    ("mod", 4),
];
impl Parser {
    pub(crate) fn new(src: &str) -> Parser {
        Parser {
            toks: tokenize(src),
            pos: 0,
            names: HashMap::new(),
            order: vec![],
            next_anon: 0,
        }
    }
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }
    fn eat(&mut self, p: &str) -> bool {
        if matches!(self.peek(), Some(Tok::Punct(q)) if q == p) {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, p: &str) {
        assert!(
            self.eat(p),
            "expected `{p}` at token {} ({:?})",
            self.pos,
            self.peek()
        );
    }
    fn var(&mut self, n: &str) -> T {
        if n == "_" {
            self.next_anon += 1;
            let id = self.names.len() + 10_000 + self.next_anon; // renumbered by `renumber`
            return V(id);
        }
        let len = self.names.len();
        let id = *self.names.entry(n.to_string()).or_insert(len);
        if id == len {
            self.order.push(n.to_string());
        }
        V(id)
    }
    fn primary(&mut self) -> T {
        let t = self.peek().cloned().expect("unexpected end of input");
        self.pos += 1;
        match t {
            Tok::Var(n) => self.var(&n),
            Tok::Atom(a) => {
                if self.eat("(") {
                    let mut args = vec![self.term(9)];
                    while self.eat(",") {
                        args.push(self.term(9));
                    }
                    self.expect(")");
                    F(a, args)
                } else {
                    F(a, vec![])
                }
            }
            Tok::Punct(p) if p == "(" => {
                let t = self.term(10);
                self.expect(")");
                t
            }
            Tok::Punct(p) if p == "[" => {
                if self.eat("]") {
                    return nil();
                }
                let mut items = vec![self.term(9)];
                while self.eat(",") {
                    items.push(self.term(9));
                }
                let tail = if self.eat("|") { self.term(9) } else { nil() };
                self.expect("]");
                items.into_iter().rev().fold(tail, |t, h| cons(h, t))
            }
            Tok::Punct(p) if p == "!" => atom("!"),
            Tok::Punct(p) if p == "\\+" => app("\\+", vec![self.term(7)]),
            Tok::Punct(p) if p == "-" => match self.peek().cloned() {
                Some(Tok::Atom(d)) if d.chars().all(|c| c.is_ascii_digit()) => {
                    self.pos += 1;
                    atom(&format!("-{d}"))
                }
                _ => panic!("bad prefix minus"),
            },
            other => panic!("unexpected token {other:?}"),
        }
    }
    /// Precedence climbing; `maxp` 9 = argument level (no comma operator), 10 = parenthesised.
    pub(crate) fn term(&mut self, maxp: u8) -> T {
        let mut lhs = self.primary();
        loop {
            let op = match self.peek() {
                Some(Tok::Punct(p)) => p.clone(),
                Some(Tok::Atom(a)) if a == "is" || a == "mod" => a.clone(),
                _ => break,
            };
            let Some(&(_, p)) = INFIX.iter().find(|(o, _)| *o == op) else {
                break;
            };
            if p > maxp.min(8) && !(maxp == 10) && p > maxp {
                break;
            }
            self.pos += 1;
            let rhs = if p == 7 {
                self.term(6)
            } else {
                self.term(p - 1)
            };
            lhs = F(op, vec![lhs, rhs]);
        }
        lhs
    }
    fn at_end(&self) -> bool {
        self.pos >= self.toks.len()
    }
}
#[derive(Clone, Debug)]
pub(crate) struct Clause {
    pub(crate) head: T,
    pub(crate) body: Vec<T>,
}
/// Compact the variable ids of a clause to 0..n (anonymous `_` get fresh ids).
pub(crate) fn renumber(c: Clause) -> (Clause, usize) {
    let mut vs = vec![];
    vars_of(&c.head, &mut vs);
    c.body.iter().for_each(|g| vars_of(g, &mut vs));
    let map: HashMap<usize, usize> = vs.iter().enumerate().map(|(i, v)| (*v, i)).collect();
    fn re(t: &T, m: &HashMap<usize, usize>) -> T {
        match t {
            V(v) => V(m[v]),
            F(f, a) => F(f.clone(), a.iter().map(|x| re(x, m)).collect()),
        }
    }
    (
        Clause {
            head: re(&c.head, &map),
            body: c.body.iter().map(|g| re(g, &map)).collect(),
        },
        vs.len(),
    )
}
pub(crate) fn parse_program(src: &str) -> Vec<(Clause, usize)> {
    let mut p = Parser::new(src);
    let mut out = vec![];
    while !p.at_end() {
        p.names.clear();
        p.order.clear();
        let head = p.term(9);
        let mut body = vec![];
        if p.eat(":-") {
            body.push(p.term(9));
            while p.eat(",") {
                body.push(p.term(9));
            }
        }
        p.expect(".");
        out.push(renumber(Clause { head, body }));
    }
    out
}
/// Parse `t1, t2, ... .` as a query; returns the goals and the named variables in order of appearance.
pub(crate) fn parse_query(src: &str) -> (Vec<T>, Vec<String>, usize) {
    let mut p = Parser::new(src);
    let mut goals = vec![p.term(9)];
    while p.eat(",") {
        goals.push(p.term(9));
    }
    p.expect(".");
    let n = p.names.len() + p.next_anon;
    // anonymous variables get ids >= 10000: remap them above the named ones
    fn re(t: &T, base: usize) -> T {
        match t {
            V(v) if *v >= 10_000 => V(base + (v - 10_000)),
            V(v) => V(*v),
            F(f, a) => F(f.clone(), a.iter().map(|x| re(x, base)).collect()),
        }
    }
    let base = p.names.len();
    let goals = goals.iter().map(|g| re(g, base)).collect();
    (goals, p.order.clone(), n + 1)
}
/// Parse both sides of an equation with ONE parser, so that a name means the same variable on both sides (and different names differ).
pub(crate) fn parse_pair(a: &str, b: &str) -> (T, T) {
    let mut p = Parser::new(&format!("pair({a},{b})"));
    let F(_, mut args) = p.term(9) else {
        panic!("pair expected")
    };
    let right = args.pop().expect("two sides");
    (args.pop().expect("two sides"), right)
}
pub(crate) fn parse_one(src: &str) -> T {
    let mut p = Parser::new(src);
    p.term(9)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terms::show;

    #[test]
    fn variables_are_numbered_in_order_and_lists_have_tails() {
        assert_eq!(show(&parse_one("f(X, [1,2|T], X)")), "f(_0,[1,2|_1],_0)");
    }

    #[test]
    fn infix_operators_bind_by_precedence() {
        assert_eq!(show(&parse_one("X is 1 + 2 * 3")), "is(_0,+(1,*(2,3)))");
    }
}
